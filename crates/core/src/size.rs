//! Taille lisible d'un Élément (base 1 000, comme le Finder).

/// Unité d'une taille affichée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeUnit {
    Bytes,
    Kilobytes,
    Megabytes,
    Gigabytes,
}

/// Convertit un nombre d'octets en valeur et unité lisibles, arrondies au dixième
/// au-delà de l'octet : `1_200` → `(1.2, Kilobytes)`.
pub fn human_size(bytes: u64) -> (f64, SizeUnit) {
    const UNITS: [SizeUnit; 3] = [
        SizeUnit::Kilobytes,
        SizeUnit::Megabytes,
        SizeUnit::Gigabytes,
    ];
    if bytes < 1_000 {
        return (bytes as f64, SizeUnit::Bytes);
    }
    let mut value = bytes as f64 / 1_000.;
    let mut unit = 0;
    // Passer à l'unité suivante quand l'arrondi atteindrait 1 000 (« 1 000 Ko »).
    while (value * 10.).round() >= 10_000. && unit + 1 < UNITS.len() {
        value /= 1_000.;
        unit += 1;
    }
    ((value * 10.).round() / 10., UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_round_to_the_tenth_in_the_largest_fitting_unit() {
        assert_eq!(human_size(0), (0., SizeUnit::Bytes));
        assert_eq!(human_size(42), (42., SizeUnit::Bytes));
        assert_eq!(human_size(999), (999., SizeUnit::Bytes));
        assert_eq!(human_size(1_000), (1., SizeUnit::Kilobytes));
        assert_eq!(human_size(1_200), (1.2, SizeUnit::Kilobytes));
        assert_eq!(human_size(999_960), (1., SizeUnit::Megabytes));
        assert_eq!(human_size(3_400_000), (3.4, SizeUnit::Megabytes));
        assert_eq!(human_size(2_000_000_000), (2., SizeUnit::Gigabytes));
    }
}
