//! Recherche floue dans l'Historique : chaque frappe du champ de recherche classe les
//! Éléments dont le texte contient les lettres tapées, dans l'ordre, même espacées.
//!
//! La comparaison ignore la casse et les accents (« ete » trouve « Été »). Une requête
//! de plusieurs mots exige chacun d'eux. Le classement favorise, dans l'ordre :
//! les lettres consécutives, celles qui ouvrent un mot, puis celles qui arrivent tôt
//! dans le texte. À score égal, l'Élément le plus récent passe devant.

use std::ops::Range;

/// Points par lettre trouvée.
const MATCH: i32 = 16;
/// Bonus d'une lettre qui suit directement la précédente.
const CONSECUTIVE: i32 = 16;
/// Bonus d'une lettre qui ouvre un mot, et supplément quand c'est la première du mot
/// cherché (« mdp » vise « mot de passe »).
const WORD_START: i32 = 14;
const FIRST_AT_WORD_START: i32 = 8;
/// Pénalité d'un trou entre deux lettres, plus un point par octet sauté.
const GAP_OPEN: i32 = 3;
const GAP_MAX: i32 = 20;
/// Pénalité d'un début tardif : un point tous les 4 octets, au plus 12.
const LATE_START_MAX: i32 = 12;
/// Occurrences exactes examinées au plus par mot : au-delà, le gain est négligeable.
const MAX_OCCURRENCES: usize = 16;
/// Pour classer, les occurrences exactes ne sont cherchées que dans les premiers octets
/// d'un texte : un très long texte reste ainsi aussi rapide qu'un court. Au-delà, il
/// est classé sur sa correspondance espacée. Le surlignage, lui, cherche partout.
const RANK_SCAN_BYTES: usize = 4_096;

/// Une requête préparée : ses mots, en minuscules et sans accents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    terms: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Query {
        Query {
            terms: text
                .split_whitespace()
                .map(|word| word.chars().map(fold).collect())
                .collect(),
        }
    }

    /// Vrai si la requête ne contient aucun mot : tout l'Historique est montré.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Indices des textes de `index` qui correspondent, du meilleur au moins bon ; à
    /// score égal, l'ordre d'origine (le plus récent d'abord). Une requête vide garde
    /// tout, dans l'ordre d'origine.
    pub fn rank(&self, index: &Index) -> Vec<usize> {
        self.rank_among(index, 0..index.len())
    }

    /// Comme [`Query::rank`], mais seulement parmi `candidates` (indices dans `index`) :
    /// pendant la frappe, quand la requête [prolonge](Query::narrows) la précédente,
    /// il suffit de reclasser les résultats précédents.
    pub fn rank_among(
        &self,
        index: &Index,
        candidates: impl IntoIterator<Item = usize>,
    ) -> Vec<usize> {
        let mut hits: Vec<(i32, usize)> = candidates
            .into_iter()
            .filter_map(|at| {
                let haystack = index.haystacks.get(at)?;
                Some((self.score_in(haystack)?, at))
            })
            .collect();
        // À score égal, l'ordre d'origine : le plus récent d'abord.
        hits.sort_unstable_by_key(|&(score, at)| (std::cmp::Reverse(score), at));
        hits.into_iter().map(|(_, at)| at).collect()
    }

    /// Vrai si tout texte qui correspond à `self` correspond aussi à `previous` : la
    /// requête précédente, prolongée d'une ou plusieurs lettres ou de nouveaux mots.
    pub fn narrows(&self, previous: &Query) -> bool {
        let Some((last, rest)) = previous.terms.split_last() else {
            return false;
        };
        self.terms.len() >= previous.terms.len()
            && self.terms[..rest.len()] == *rest
            && self.terms[rest.len()].starts_with(last.as_str())
    }

    /// Score de `text`, ou `None` s'il ne correspond pas.
    pub fn score(&self, text: &str) -> Option<i32> {
        self.score_in(&Haystack::new(text, false))
    }

    /// Plages d'octets de `text` qui correspondent à la requête, triées et fusionnées,
    /// pour les surligner. Vide si `text` ne correspond pas.
    pub fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        let haystack = Haystack::new(text, true);
        let mut positions = Vec::new();
        for term in &self.terms {
            match best_match(term, &haystack.folded, usize::MAX) {
                Some((_, found)) => positions.extend(found),
                None => return Vec::new(),
            }
        }
        positions.sort_unstable();
        positions.dedup();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for position in positions {
            let range = haystack.original_range(position);
            match ranges.last_mut() {
                Some(last) if last.end == range.start => last.end = range.end,
                _ => ranges.push(range),
            }
        }
        ranges
    }

    fn score_in(&self, haystack: &Haystack) -> Option<i32> {
        if self.is_empty() {
            return Some(0);
        }
        self.terms.iter().try_fold(0, |total, term| {
            Some(total + best_match(term, &haystack.folded, RANK_SCAN_BYTES)?.0)
        })
    }
}

/// Les textes où chercher, déjà repliés (minuscules, sans accents) : on les prépare une
/// fois, puis chaque frappe ne fait que comparer.
#[derive(Default)]
pub struct Index {
    haystacks: Vec<Haystack>,
}

impl Index {
    pub fn new<'a>(texts: impl IntoIterator<Item = &'a str>) -> Index {
        Index {
            haystacks: texts
                .into_iter()
                .map(|text| Haystack::new(text, false))
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.haystacks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.haystacks.is_empty()
    }

    /// Retire le texte d'indice `at` (Élément supprimé) ; les suivants reculent d'un cran.
    pub fn remove(&mut self, at: usize) {
        if at < self.haystacks.len() {
            self.haystacks.remove(at);
        }
    }
}

/// Un texte replié, caractère pour caractère : les recherches de `str` (très rapides)
/// s'y appliquent. Pour un texte ASCII, un offset du texte replié est celui du texte
/// d'origine ; sinon `origins` donne, pour chaque octet du texte replié, l'offset du
/// caractère d'origine (plus un dernier : la longueur du texte d'origine). Seul le
/// surlignage en a besoin : l'index ne le garde pas.
struct Haystack {
    folded: Box<str>,
    origins: Option<Box<[u32]>>,
}

impl Haystack {
    fn new(text: &str, with_origins: bool) -> Haystack {
        if text.is_ascii() {
            return Haystack {
                folded: text.to_ascii_lowercase().into(),
                origins: None,
            };
        }
        if !with_origins {
            return Haystack {
                folded: text.chars().map(fold).collect::<String>().into(),
                origins: None,
            };
        }
        let mut folded = String::with_capacity(text.len());
        let mut origins = Vec::with_capacity(text.len() + 1);
        for (offset, c) in text.char_indices() {
            let c = fold(c);
            folded.push(c);
            origins.extend(std::iter::repeat_n(offset as u32, c.len_utf8()));
        }
        origins.push(text.len() as u32);
        Haystack {
            folded: folded.into(),
            origins: Some(origins.into()),
        }
    }

    /// Plage d'octets, dans le texte d'origine, du caractère replié à l'offset `at`.
    fn original_range(&self, at: usize) -> Range<usize> {
        let len = self.folded[at..].chars().next().map_or(1, char::len_utf8);
        match &self.origins {
            None => at..at + len,
            Some(origins) => origins[at] as usize..origins[at + len] as usize,
        }
    }
}

/// Meilleure correspondance du mot `term` dans le texte replié `hay` (occurrences
/// exactes cherchées dans ses `scan` premiers octets) : son score et l'offset de chaque
/// lettre. La meilleure occurrence exacte est comparée à la correspondance espacée la
/// plus serrée, et la mieux notée l'emporte.
fn best_match(term: &str, hay: &str, scan: usize) -> Option<(i32, Vec<usize>)> {
    // Premier passage, qui s'arrête dès que tout le mot est trouvé : écarte vite la
    // plupart des textes qui ne correspondent pas.
    // `stop` : juste après la dernière lettre lue au plus tôt (frontière de caractère).
    let mut stop = 0;
    for c in term.chars() {
        stop += hay[stop..].find(c)? + c.len_utf8();
    }
    let letters = |at: usize| term.char_indices().map(move |(i, _)| at + i);
    // Les occurrences arrivent dans l'ordre du texte : la première qui ouvre un mot ne
    // peut plus être battue (les suivantes commencent plus tard).
    let mut best: Option<(i32, usize)> = None;
    let mut scan = scan.min(hay.len());
    while !hay.is_char_boundary(scan) {
        scan -= 1;
    }
    let mut from = 0;
    for _ in 0..MAX_OCCURRENCES {
        let Some(found) = hay[from..scan].find(term) else {
            break;
        };
        let at = from + found;
        from = at + term.chars().next().map_or(1, char::len_utf8);
        let score = score_positions(letters(at), hay);
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, at));
        }
        if starts_word(hay, at) {
            break;
        }
    }
    let positions = tightest_subsequence(term, hay, stop);
    let scattered = score_positions(positions.iter().copied(), hay);
    match best {
        Some((score, at)) if score >= scattered => Some((score, letters(at).collect())),
        _ => Some((scattered, positions)),
    }
}

/// Offsets des lettres de `term` dans la fenêtre la plus courte qui se termine juste
/// avant `stop` (fin de la dernière lettre lue au plus tôt) : on recule depuis `stop`
/// pour resserrer le début, puis on relit la fenêtre au plus tôt.
fn tightest_subsequence(term: &str, hay: &str, stop: usize) -> Vec<usize> {
    let mut wanted = term.chars().rev().peekable();
    let mut start = 0;
    for (at, c) in hay[..stop].char_indices().rev() {
        if wanted.peek() == Some(&c) {
            wanted.next();
            if wanted.peek().is_none() {
                start = at;
                break;
            }
        }
    }
    let mut wanted = term.chars().peekable();
    let mut positions = Vec::with_capacity(term.len());
    for (at, c) in hay[start..stop].char_indices() {
        if wanted.peek() == Some(&c) {
            wanted.next();
            positions.push(start + at);
        }
    }
    positions
}

/// Vrai si l'offset `at` de `hay` ouvre un mot.
fn starts_word(hay: &str, at: usize) -> bool {
    hay[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric())
}

/// Score des lettres trouvées aux offsets `positions`. Trous et début tardif sont
/// comptés en octets : c'est un caractère pour du texte sans accents, et bien plus
/// rapide à mesurer.
fn score_positions(positions: impl IntoIterator<Item = usize>, hay: &str) -> i32 {
    let mut score = 0;
    let mut previous: Option<(usize, usize)> = None;
    for position in positions {
        score += MATCH;
        if starts_word(hay, position) {
            score += WORD_START;
            if previous.is_none() {
                score += FIRST_AT_WORD_START;
            }
        }
        match previous {
            None => score -= (position.min(4 * LATE_START_MAX as usize) / 4) as i32,
            Some((_, after)) if after == position => score += CONSECUTIVE,
            Some((_, after)) => {
                score -= (GAP_OPEN + (position - after).min(GAP_MAX as usize) as i32).min(GAP_MAX)
            }
        }
        let len = hay[position..].chars().next().map_or(1, char::len_utf8);
        previous = Some((position, position + len));
    }
    score
}

/// Caractère comparable : en minuscule et sans accent pour les lettres latines usuelles.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(query: &str, texts: &[&str]) -> Vec<usize> {
        Query::new(query).rank(&Index::new(texts.iter().copied()))
    }

    #[test]
    fn letters_must_appear_in_order() {
        assert_eq!(rank("abc", &["a b c", "cba", "xaxbxc"]), vec![0, 2]);
        assert_eq!(rank("zzz", &["abc"]), Vec::<usize>::new());
    }

    #[test]
    fn an_empty_query_keeps_everything_in_order() {
        assert_eq!(rank("", &["b", "a"]), vec![0, 1]);
        assert_eq!(rank("   ", &["b", "a"]), vec![0, 1]);
        assert!(Query::new(" ").is_empty());
    }

    #[test]
    fn case_and_accents_are_ignored() {
        assert_eq!(rank("ete", &["Été indien"]), vec![0]);
        assert_eq!(rank("ÉTÉ", &["ete"]), vec![0]);
        assert_eq!(rank("garcon", &["Garçon"]), vec![0]);
    }

    #[test]
    fn consecutive_letters_beat_scattered_ones() {
        // Le plus récent (indice 0) est le moins bon : le classement doit l'emporter.
        assert_eq!(rank("fac", &["f-a-c", "facture"]), vec![1, 0]);
    }

    #[test]
    fn word_starts_beat_the_middle_of_a_word() {
        assert_eq!(rank("pas", &["compas", "pasty"]), vec![1, 0]);
        assert_eq!(rank("mdp", &["amdpx", "mot de passe"]), vec![1, 0]);
    }

    #[test]
    fn early_matches_beat_late_ones() {
        let late = format!("{} facture", "x".repeat(60));
        assert_eq!(rank("facture", &[&late, "facture"]), vec![1, 0]);
    }

    #[test]
    fn ties_keep_the_most_recent_first() {
        assert_eq!(rank("note", &["note", "note", "note"]), vec![0, 1, 2]);
    }

    #[test]
    fn every_word_of_the_query_must_match() {
        assert_eq!(
            rank("rue paris", &["12 rue de Lyon", "8 rue de Paris", "Paris"]),
            vec![1]
        );
    }

    #[test]
    fn an_exact_occurrence_is_preferred_to_an_earlier_scattered_one() {
        let query = Query::new("abc");
        assert_eq!(query.highlights("a_b_c abc"), vec![6..9]);
    }

    #[test]
    fn highlights_are_byte_ranges_of_the_original_text() {
        let query = Query::new("ete");
        let text = "Un été";
        let ranges = query.highlights(text);
        assert_eq!(ranges, vec![3..8]);
        assert_eq!(&text[3..8], "été");
        assert_eq!(Query::new("fct").highlights("facture"), vec![0..1, 2..4]);
        assert_eq!(Query::new("xyz").highlights("facture"), vec![]);
    }

    #[test]
    fn highlights_cover_every_word() {
        assert_eq!(
            Query::new("rue paris").highlights("8 rue de Paris"),
            vec![2..5, 9..14]
        );
    }

    #[test]
    fn scattered_matches_use_the_tightest_window() {
        // Le « a » du début ne doit pas être retenu : « a…b » plus loin est plus serré.
        assert_eq!(
            Query::new("ab").highlights("a xxxxx a-b"),
            vec![8..9, 10..11]
        );
    }

    #[test]
    fn removing_a_text_shifts_the_following_ones() {
        let mut index = Index::new(["note", "autre", "note bis"]);
        index.remove(0);
        index.remove(9);
        assert_eq!(index.len(), 2);
        assert_eq!(Query::new("note").rank(&index), vec![1]);
    }

    #[test]
    fn ascii_and_accented_texts_rank_alike() {
        assert_eq!(rank("cafe", &["café", "cafe"]), vec![0, 1]);
        assert_eq!(Query::new("cafe").highlights("café"), vec![0..5]);
    }

    #[test]
    fn longer_queries_narrow_the_previous_ones() {
        let q = Query::new;
        assert!(q("ru").narrows(&q("r")));
        assert!(q("rue p").narrows(&q("rue")));
        assert!(q("rue pa").narrows(&q("rue p")));
        assert!(!q("rue").narrows(&q("rue p")));
        assert!(!q("ab").narrows(&q("b")));
        assert!(!q("a").narrows(&q("")));
    }

    #[test]
    fn ranking_among_candidates_matches_a_full_ranking() {
        let texts = ["facture mai", "fa", "f-a-c", "facture", "xyz"];
        let index = Index::new(texts);
        let all = Query::new("fac").rank(&index);
        let narrowed = Query::new("fac").rank_among(&index, Query::new("fa").rank(&index));
        assert_eq!(narrowed, all);
        assert_eq!(all, vec![0, 3, 2]);
    }

    #[test]
    fn scattered_matches_may_end_on_a_multibyte_character() {
        // Dernière lettre sur plusieurs octets, sans occurrence exacte : aucune panique.
        assert!(Query::new("пт").score("привет").is_some());
        assert!(Query::new("5€").score("5 €").is_some());
        assert!(Query::new("日本").score("日x本").is_some());
        assert!(Query::new("cœ").score("c xœ").is_some());
        assert_eq!(Query::new("5€").highlights("5 €"), vec![0..1, 2..5]);
        // Seule occurrence exacte au-delà de la zone examinée pour le classement.
        let far = format!("{}€", "x".repeat(5_000));
        assert_eq!(Query::new("€").rank(&Index::new([far.as_str()])), vec![0]);
        assert_eq!(Query::new("€").highlights(&far), vec![5_000..5_003]);
    }

    #[test]
    fn an_exact_occurrence_never_lowers_the_score() {
        let scattered = Query::new("mdp").score("mot de passe").unwrap();
        assert_eq!(
            Query::new("mdp").score("mot de passe amdp"),
            Some(scattered)
        );
    }

    #[test]
    fn scores_are_exposed_for_matching_texts_only() {
        assert!(Query::new("pa").score("pasty").is_some());
        assert_eq!(Query::new("zz").score("pasty"), None);
    }
}
