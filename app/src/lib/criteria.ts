// Editing a list of weighted criteria. Weights are percentages adding up to 100.
import type { Criterion } from './api';

/** Holds the choices for every kind of criterion, so switching loses nothing. */
export interface Draft {
  key: number;
  aim: Criterion['aim'];
  field: string;
  squared: boolean;
  per: string;
  log: boolean;
  cases: string;
  population: string;
  chi_square: boolean;
  flows: string;
  beyond_chance: boolean;
  weight: number;
}

let keys = 0;

export const blank = (): Draft => ({
  key: keys++, aim: 'equal-totals', field: '', squared: true, per: '', log: false, cases: '', population: '', chi_square: false,
  flows: '', beyond_chance: true, weight: 100,
});

export function toCriterion(d: Draft): Criterion {
  const { aim, weight, field } = d;
  if (aim === 'equal-totals') return { aim, field, squared: d.squared, weight };
  if (aim === 'similar-values') return { aim, field, per: d.per || null, log: d.log, weight };
  if (aim === 'moves-inside') return { aim, flows: d.flows, beyond_chance: d.beyond_chance, weight };
  return { aim, cases: d.cases, population: d.population, chi_square: d.chi_square, weight };
}

export function toDrafts(criteria: Criterion[]): Draft[] {
  const total = criteria.reduce((sum, c) => sum + c.weight, 0);
  return criteria.map((c) => {
    const draft = { ...blank(), ...c, weight: (100 * c.weight) / total };
    return { ...draft, per: draft.per ?? '' };
  });
}

export const equalise = (n: number) => Array<number>(n).fill(100 / n);

/** Sets one weight and shares the rest out in the proportions they had. */
export function reweigh(weights: number[], i: number, value: number): number[] {
  const others = weights.reduce((sum, w, j) => (j === i ? sum : sum + w), 0);
  return weights.map((w, j) => {
    if (j === i) return value;
    return others > 0 ? (w * (100 - value)) / others : (100 - value) / (weights.length - 1);
  });
}
