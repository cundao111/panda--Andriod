//! Small, read-only shape descriptors. Only the capture worker runs this matcher.
use super::{
    catalog::{CATALOG, VARIANTS},
    features::{describe, diff, Features},
    Decision, Frame, Label, Reject, HEIGHT, WIDTH,
};
use config_schema::weapon::Vision;

pub fn catalog() -> impl ExactSizeIterator<Item = (&'static str, &'static str)> {
    CATALOG.iter().map(|&(id, name, _)| (id, name))
}

pub(crate) struct Builtin {
    // Construct labels once. Disabled classes still compete to prevent a false
    // match to a similar enabled weapon when the real class has no profile.
    labels: Vec<Option<Label>>,
}
impl Builtin {
    pub fn new(mut enabled: impl FnMut(&str) -> bool) -> Option<Self> {
        let labels: Vec<_> = catalog()
            .map(|(id, _)| enabled(id).then(|| Label::Weapon(id.to_owned())))
            .collect();
        labels
            .iter()
            .any(Option::is_some)
            .then_some(Self { labels })
    }
    pub fn classify(&self, frame: Frame<'_>, settings: &Vision) -> Decision<'_> {
        let mut gray = [0; WIDTH * HEIGHT];
        // Non-identical sampling grids reduce aliasing of thin bright strokes.
        // The first two must agree with a safe margin for the early exit.
        let queries = [(128, 45), (96, 48), (80, 39)]
            .into_iter()
            .filter_map(|(width, percent)| {
                let (lo, hi) = frame.normalize_at(&mut gray, width)?;
                if hi < 105 || hi.saturating_sub(lo) < 40 {
                    return None;
                }
                let threshold = lo + ((hi - lo) as u32 * percent / 100) as u8;
                describe(&gray, threshold)
            });
        self.decide(queries, settings)
    }

    fn decide(&self, queries: impl Iterator<Item = Features>, settings: &Vision) -> Decision<'_> {
        let mut distances = [u32::MAX; CATALOG.len()];
        let mut votes = [0u8; CATALOG.len()];
        let mut valid = 0;
        for query in queries {
            valid += 1;
            let (mut best, mut second, mut index) = (u32::MAX, u32::MAX, 0);
            let mut current =
                std::array::from_fn::<_, { CATALOG.len() }, _>(|i| diff(&query, &CATALOG[i].2));
            for &(i, ref feature) in VARIANTS {
                current[i] = current[i].min(diff(&query, feature));
            }
            for (i, d) in current.into_iter().enumerate() {
                distances[i] = distances[i].min(d);
                if d < best {
                    second = best;
                    best = d;
                    index = i;
                } else {
                    second = second.min(d);
                }
            }
            if best < second {
                votes[index] += 1;
            }
            if valid == 2 && votes[index] == 2 && best < 320 && second - best > 280 {
                break;
            }
        }
        if valid < 2 {
            return Decision::reject(Reject::InsufficientDetail);
        }
        let (mut best, mut second, mut index) = (u32::MAX, u32::MAX, 0);
        for (i, d) in distances.into_iter().enumerate() {
            if d < best {
                second = best;
                best = d;
                index = i;
            } else {
                second = second.min(d);
            }
        }
        let score = |d: u32| (1.0 - d as f32 / 3000.).max(0.);
        let (score, runner_up) = (score(best), score(second));
        let rejection = if score < settings.min_score.max(0.84) {
            Some(Reject::LowScore)
        } else if votes[index] < 2 || score - runner_up < settings.min_margin.max(0.055) {
            Some(Reject::Ambiguous)
        } else if self.labels[index].is_none() {
            Some(Reject::Disabled)
        } else {
            None
        };
        Decision {
            label: self.labels[index].as_ref().filter(|_| rejection.is_none()),
            score,
            runner_up,
            rejection,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn stable_ids_and_all_descriptors_round_trip() {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let all = Builtin::new(|_| true).unwrap();
        for (id, name, descriptor) in CATALOG {
            assert!(ids.insert(id) && names.insert(name));
            assert!(
                id.len() <= 48
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
            let decision = all.decide([*descriptor; 2].into_iter(), &Vision::default());
            assert_eq!(decision.label, Some(&Label::Weapon(id.to_string())));
        }
        for &(index, descriptor) in VARIANTS {
            let decision = all.decide([descriptor; 2].into_iter(), &Vision::default());
            assert_eq!(
                decision.label,
                Some(&Label::Weapon(CATALOG[index].0.to_string()))
            );
        }
        assert_eq!(ids.len(), 53);
    }

    #[test]
    fn disabled_classes_vote_and_different_scales_cannot_force_a_tie() {
        let id = |key: &str| CATALOG.iter().find(|x| x.0 == key).unwrap().2;
        let ak = id("akm");
        let beryl = id("m762");
        let r = Builtin::new(|key| key == "m762").unwrap();
        let eval = |a: &[Features]| r.decide(a.iter().copied(), &Vision::default()).rejection;
        assert_eq!(eval(&[ak, ak]), Some(Reject::Disabled));
        assert_eq!(eval(&[ak, beryl]), Some(Reject::Ambiguous));
        assert_eq!(eval(&[ak, beryl, beryl]), Some(Reject::Ambiguous));
        assert_eq!(eval(&[beryl]), Some(Reject::InsufficientDetail));
        assert_eq!(eval(&[beryl, beryl]), None);
        assert!(Builtin::new(|_| false).is_none());
    }

    #[test]
    fn all_feature_classes_survive_small_numeric_perturbations() {
        let r = Builtin::new(|_| true).unwrap();
        for (id, _, original) in CATALOG {
            for shift in 0..12 {
                let mut x = *original;
                for (i, v) in x.iter_mut().enumerate() {
                    *v = v.saturating_add_signed(((i * 17 + shift) % 5) as i8 - 2);
                }
                let d = r.decide([x, x].into_iter(), &Vision::default());
                assert_eq!(d.label, Some(&Label::Weapon(id.to_string())));
            }
        }
    }
}
