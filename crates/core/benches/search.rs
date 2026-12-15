//! Benchmark de la recherche : objectif de moins de 16 ms par frappe sur 10 000
//! Éléments (spec V1). `cargo bench -p pasty-core --bench search`.
//!
//! L'Historique simulé mêle, de façon reproductible, des textes courts (80 %), moyens
//! (15 %) et longs (5 %, jusqu'à 20 000 caractères, la limite lue par le Panneau).
//! Chaque requête est tapée lettre par lettre, comme dans le Panneau (une frappe qui
//! prolonge la requête ne reclasse que les résultats précédents) ; chaque frappe garde
//! le meilleur de plusieurs essais (le moins perturbé par la charge de la machine), et
//! la requête le temps de sa frappe la plus lente. La requête entière sur tout
//! l'Historique (sans frappe précédente : collage, retour arrière) doit aussi tenir.
//!
//! Le temps retenu est le temps CPU du thread (`CLOCK_THREAD_CPUTIME_ID`) : il ne
//! compte pas les moments où d'autres processus occupent la machine, contrairement au
//! temps écoulé, affiché à côté.

use std::time::{Duration, Instant};

/// Temps CPU consommé par le thread courant.
#[allow(unsafe_code)]
fn thread_cpu_time() -> Duration {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY : `now` est un `timespec` valide, écrit par l'appel.
    let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
    assert_eq!(status, 0, "horloge CPU du thread indisponible");
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

use pasty_core::{Index, Query};

const ITEMS: usize = 10_000;
const BUDGET: Duration = Duration::from_millis(16);
const MAX_CHARS: usize = 20_000;
const RUNS: usize = 15;

const WORDS: &[&str] = &[
    "facture",
    "réunion",
    "adresse",
    "mot",
    "de",
    "passe",
    "rue",
    "Paris",
    "lundi",
    "projet",
    "été",
    "https://exemple.fr/page",
    "merci",
    "bonjour",
    "client",
    "devis",
    "le",
    "la",
    "les",
    "et",
    "un",
    "une",
    "pour",
    "avec",
    "fn",
    "main()",
    "let",
    "x",
    "SELECT",
    "FROM",
    "items",
    "where",
    "Garçon",
    "café",
    "123",
    "2026-12-14",
    "note",
    "signature",
    "téléphone",
    "06 12 34 56 78",
    "commande",
    "livraison",
    "équipe",
];

/// Générateur pseudo-aléatoire minimal (xorshift), pour un corpus reproductible.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn corpus() -> Vec<String> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    (0..ITEMS)
        .map(|_| {
            let words = match rng.below(100) {
                0..80 => 3 + rng.below(30),
                80..95 => 50 + rng.below(200),
                _ => 1_000 + rng.below(3_000),
            };
            let mut text = String::new();
            for _ in 0..words {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(WORDS[rng.below(WORDS.len())]);
            }
            text.chars().take(MAX_CHARS).collect()
        })
        .collect()
}

fn main() {
    let texts = corpus();
    let chars: usize = texts.iter().map(|text| text.chars().count()).sum();
    println!(
        "{ITEMS} Éléments, {chars} caractères ({} en moyenne)",
        chars / ITEMS
    );
    let started = Instant::now();
    let index = Index::new(texts.iter().map(String::as_str));
    println!(
        "préparation de l'index : {:?} (une fois, en arrière-plan à l'ouverture du Panneau)",
        started.elapsed()
    );
    let mut worst = Duration::ZERO;
    let mut worst_full = Duration::ZERO;
    for query in [
        "fac",
        "facture",
        "mdp",
        "rue paris",
        "ete",
        "zqx",
        "https exemple",
    ] {
        // Requête entière sur tout l'Historique, pour information.
        let mut full = Duration::MAX;
        for _ in 0..RUNS {
            let started = thread_cpu_time();
            Query::new(query).rank(&index);
            full = full.min(thread_cpu_time() - started);
        }
        // Frappe par frappe, comme le Panneau : une requête qui prolonge la précédente
        // ne reclasse que ses résultats. Pour chaque frappe, le meilleur de RUNS essais.
        let letters = query.chars().count();
        let mut cpu = vec![Duration::MAX; letters];
        let mut wall = vec![Duration::MAX; letters];
        let mut hits = 0;
        for _ in 0..RUNS {
            let mut previous: Option<(Query, Vec<usize>)> = None;
            let ends = query.char_indices().map(|(i, c)| i + c.len_utf8());
            for (keystroke, end) in ends.enumerate() {
                let (started, clock) = (thread_cpu_time(), Instant::now());
                let typed = Query::new(&query[..end]);
                let ranked = match previous.take() {
                    Some((before, results)) if typed.narrows(&before) => {
                        typed.rank_among(&index, results)
                    }
                    _ => typed.rank(&index),
                };
                cpu[keystroke] = cpu[keystroke].min(thread_cpu_time() - started);
                wall[keystroke] = wall[keystroke].min(clock.elapsed());
                hits = ranked.len();
                previous = Some((typed, ranked));
            }
        }
        let slowest = cpu.iter().max().copied().unwrap_or_default();
        let slowest_wall = wall.iter().max().copied().unwrap_or_default();
        println!(
            "{query:>14} : {hits:>5} résultats ; frappe la plus lente {slowest:.2?} CPU \
             ({slowest_wall:.2?} écoulé) ; requête entière {full:.2?} CPU"
        );
        worst = worst.max(slowest);
        worst_full = worst_full.max(full);
    }
    println!(
        "pire frappe : {worst:.2?} CPU ; pire requête entière : {worst_full:.2?} CPU \
         (objectif < {BUDGET:?})"
    );
    assert!(worst < BUDGET, "objectif de {BUDGET:?} par frappe dépassé");
    assert!(
        worst_full < BUDGET,
        "objectif de {BUDGET:?} par requête entière dépassé"
    );
}
