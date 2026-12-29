//! The distance model, against ASPIC by John Stillwell and against flows made
//! with a known decay. The
//! tables are made up, in the file format of ASPIC.

use zds_core::{
    Control,
    interaction::{Decay, Model, ModelSpec, balance, fit},
};

/// Movers and distances in km, from the file format of ASPIC.
fn read(text: &str) -> (Vec<f64>, Vec<f64>, usize) {
    let mut lines = text.lines();
    let mut block = || -> Vec<Vec<String>> {
        let count: usize = lines.next().unwrap().split_whitespace().next().unwrap().parse().unwrap();
        lines.by_ref().take(count).map(|l| l.split(',').map(str::to_owned).collect()).collect()
    };
    let (flows, _names, ground) = (block(), block(), block());
    let n = ground.len();
    let number = |s: &String| s.trim().parse::<f64>().unwrap();
    let mut movers = vec![0.0; n * n];
    for f in &flows {
        movers[(number(&f[0]) as usize - 1) * n + number(&f[1]) as usize - 1] = number(&f[2]);
    }
    let distance = |k: usize| {
        let (i, j) = (&ground[k / n], &ground[k % n]);
        let metres = if k / n == k % n { (number(&i[1]) / std::f64::consts::PI).sqrt() } else { (number(&i[2]) - number(&j[2])).hypot(number(&i[3]) - number(&j[3])) };
        metres / 1000.0
    };
    (movers, (0..n * n).map(distance).collect(), n)
}

const SMALL: &str = include_str!("data/flows_30.dat");
const LARGE: &str = include_str!("data/flows_60.dat");

/// ASPIC's own way, with its habits: a step up and then one of Newton's, rough
/// stopping, and 0.5 added to every flow. Gives beta, rounds, R² and the index
/// of dissimilarity.
fn as_aspic(text: &str, decay: Decay, inside: bool) -> (f64, usize, f64, f64) {
    let (mut movers, mut distance, n) = read(text);
    if !inside {
        (0..n).for_each(|i| (movers[i * n + i], distance[i * n + i]) = (0.0, 0.0));
    }
    let out: Vec<f64> = movers.chunks(n).map(|r| r.iter().sum()).collect();
    let into: Vec<f64> = (0..n).map(|j| (0..n).map(|i| movers[i * n + j]).sum()).collect();
    let mean = |t: &[f64]| t.iter().zip(&distance).map(|(v, d)| v * d).sum::<f64>() / t.iter().sum::<f64>();
    let goal = mean(&movers);
    let (mut beta, step) = if decay == Decay::Power { (1.0, 0.01) } else { (0.01, 0.0001) };
    let mut before = None;
    for round in 1.. {
        let weights: Vec<f64> = distance.iter().map(|&d| if d == 0.0 { 0.0 } else { decay.weight(d, beta) }).collect();
        let (mut a, mut b) = (vec![1.0; n], vec![1.0; n]);
        balance(&weights, &out, &into, &mut a, &mut b, 0.01, 500).unwrap();
        let made: Vec<f64> = (0..n * n).map(|k| a[k / n] * out[k / n] * weights[k] * b[k % n] * into[k % n] + 0.5).collect();
        let found = mean(&made);
        if (goal - found).abs() <= 0.01 {
            let (all, sum) = (movers.iter().sum::<f64>(), made.iter().sum::<f64>());
            let (mo, mp) = (all / (n * n) as f64, sum / (n * n) as f64);
            let add = |f: &dyn Fn(f64, f64) -> f64| movers.iter().zip(&made).map(|(o, p)| f(*o, *p)).sum::<f64>();
            let r2 = add(&|o, p| (o - mo) * (p - mp)).powi(2) / (add(&|o, _| (o - mo).powi(2)) * add(&|_, p| (p - mp).powi(2)));
            return (beta, round, r2, 50.0 * add(&|o, p| (o / all - p / sum).abs()));
        }
        match before.take() {
            None => (before, beta) = (Some(found), beta + step),
            Some(old) => beta -= step + (found - goal) / ((found - old) / step),
        }
    }
    unreachable!()
}

fn model(text: &str, decay: Decay, inside: bool) -> Model {
    let (movers, distance, n) = read(text);
    fit(movers, distance, n, ModelSpec { decay, inside, likely: false }, &Control::default()).unwrap()
}

#[test]
fn the_method_is_that_of_aspic() {
    use Decay::{Exponential, Power};
    // Printed by aspic.exe for the same files.
    for (text, decay, inside, beta, rounds, r2, apart) in [
        (LARGE, Power, true, 1.403514, 8, 0.99998, 1.22255),
        (LARGE, Power, false, 1.405379, 8, 0.99975, 2.09865),
        (LARGE, Exponential, true, 0.028775, 10, 0.94061, 26.38164),
        (LARGE, Exponential, false, 0.019183, 8, 0.75565, 23.06056),
        (SMALL, Power, true, 1.405367, 8, 0.99996, 1.23554),
        (SMALL, Power, false, 1.409189, 8, 0.99949, 2.75984),
        (SMALL, Exponential, true, 0.030441, 10, 0.91888, 23.95055),
        (SMALL, Exponential, false, 0.018607, 8, 0.91079, 18.68317),
    ] {
        let found = as_aspic(text, decay, inside);
        assert_eq!(found.1, rounds, "{decay:?} {inside}: {found:?}");
        assert!((found.0 - beta).abs() < 2e-6 && (found.2 - r2).abs() < 2e-5 && (found.3 - apart).abs() < 5e-5, "{decay:?} {inside}: {found:?}");
        // Fitted without the habits, beta is close to that.
        let own = model(text, decay, inside);
        assert!((own.beta / beta - 1.0).abs() < 0.01, "{decay:?} {inside}: {} and {beta}", own.beta);
    }
}

#[test]
fn a_model_keeps_all_totals_and_the_mean_distance() {
    for (decay, inside) in [(Decay::Power, true), (Decay::Power, false), (Decay::Exponential, true), (Decay::Exponential, false)] {
        let m = model(SMALL, decay, inside);
        let n = m.a.len();
        assert!(m.worst_total < 1e-8 && (m.predicted_distance / m.observed_distance - 1.0).abs() < 1e-8);
        let into = |t: &[f64], j: usize| (0..n).map(|i| t[i * n + j]).sum::<f64>();
        assert!((0..n).all(|j| (into(&m.predicted, j) / into(&m.observed, j) - 1.0).abs() < 1e-8));
        // The factors that are saved give the same flows.
        let k = 3 * n + 7;
        let out: f64 = m.observed[3 * n..4 * n].iter().sum();
        let again = m.a[3] * out * m.b[7] * into(&m.observed, 7) * decay.weight(m.distance[k], m.beta);
        assert!((again / m.predicted[k] - 1.0).abs() < 1e-8, "{again} and {}", m.predicted[k]);
    }
}

#[test]
fn a_known_decay_is_found_again() {
    let (_, distance, n) = read(SMALL);
    for (decay, beta) in [(Decay::Power, 0.4), (Decay::Power, 2.7), (Decay::Exponential, 0.002), (Decay::Exponential, 0.05), (Decay::Power, -0.5)] {
        let mass = |i: usize| 1.0 + (i * 7 % 11) as f64;
        let movers = (0..n * n).map(|k| mass(k / n) * mass(k % n + 3) * decay.weight(distance[k], beta)).collect();
        let m = fit(movers, distance.clone(), n, ModelSpec { decay, inside: true, likely: false }, &Control::default()).unwrap();
        assert!((m.beta - beta).abs() < 1e-6 && m.r_squared > 1.0 - 1e-9 && m.dissimilarity < 1e-4, "{decay:?} {beta}: {}", m.beta);
    }
}

#[test]
fn places_without_movers_stay_empty_and_hopeless_tables_are_refused() {
    let (mut movers, distance, n) = read(SMALL);
    // Nobody leaves the second place, and nobody comes to the fourth.
    (0..n).for_each(|j| (movers[n + j], movers[j * n + 3]) = (0.0, 0.0));
    let spec = ModelSpec { decay: Decay::Power, inside: false, likely: false };
    let m = fit(movers, distance.clone(), n, spec, &Control::default()).unwrap();
    assert!((0..n).all(|j| m.predicted[n + j] == 0.0 && m.predicted[j * n + 3] == 0.0));
    let refuse = |movers: Vec<f64>, distance: Vec<f64>, n: usize| fit(movers, distance, n, spec, &Control::default()).unwrap_err().to_string();
    assert!(refuse(vec![1.0; 4], vec![1.0; 4], 2).contains("at least three"));
    assert!(refuse(vec![0.0; 9], vec![1.0; 9], 3).contains("nobody moved"));
    assert!(refuse(vec![1.0; 9], vec![0.0; 9], 3).contains("same centre"));
    // All distances are equal, so nothing can be learnt from them.
    let e = refuse(vec![0.0, 2.0, 3.0, 4.0, 0.0, 6.0, 7.0, 8.0, 0.0], vec![1.0; 9], 3);
    assert!(e.contains("totals already decide"), "{e}");
    let stopped = Control::default();
    stopped.cancel();
    assert!(fit(vec![1.0; 9], distance[..9].to_vec(), 3, spec, &stopped).is_err());
}

#[test]
fn the_most_likely_beta_can_be_had() {
    let fitted = |decay, likely| {
        let (movers, distance, n) = read(SMALL);
        // Unlike the model, so that the two ways differ.
        let movers = movers.iter().enumerate().map(|(k, m)| m * (1 + k * 7 % 5) as f64).collect();
        fit(movers, distance, n, ModelSpec { decay, inside: false, likely }, &Control::default()).unwrap()
    };
    // Poisson log likelihood, less what does not depend on the model.
    let likelihood = |m: &Model| m.observed.iter().zip(&m.predicted).filter(|(_, p)| **p > 0.0).map(|(o, p)| o * p.ln() - p).sum::<f64>();
    let (usual, best) = (fitted(Decay::Power, false), fitted(Decay::Power, true));
    assert!((usual.beta - best.beta).abs() > 1e-4 && likelihood(&best) > likelihood(&usual), "{} {}", usual.beta, best.beta);
    assert!((best.predicted_distance / best.observed_distance - 1.0).abs() > 1e-6 && best.worst_total < 1e-8);
    // No beta nearby is more likely.
    let n = best.a.len();
    let out: Vec<f64> = best.observed.chunks(n).map(|r| r.iter().sum()).collect();
    let into: Vec<f64> = (0..n).map(|j| (0..n).map(|i| best.observed[i * n + j]).sum()).collect();
    for beta in [best.beta - 0.002, best.beta + 0.002] {
        let weights: Vec<f64> = (0..n * n).map(|k| if k / n == k % n { 0.0 } else { best.distance[k].powf(-beta) }).collect();
        let (mut a, mut b) = (vec![1.0; n], vec![1.0; n]);
        balance(&weights, &out, &into, &mut a, &mut b, 1e-12, 10_000).unwrap();
        let predicted = (0..n * n).map(|k| a[k / n] * out[k / n] * weights[k] * b[k % n] * into[k % n]).collect();
        assert!(likelihood(&Model { predicted, ..best.clone() }) < likelihood(&best), "{beta}");
    }
    // For the exponential decay, the mean distance already gives the most likely one.
    assert_eq!(fitted(Decay::Exponential, false).beta, fitted(Decay::Exponential, true).beta);
}
