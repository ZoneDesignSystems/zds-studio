import { showTheme } from '$platform';

type Theme = 'dark' | 'light';

/** The colour theme, dark unless the user has chosen light. */
export const theme = $state<{ name: Theme }>({ name: localStorage.getItem('theme') === 'light' ? 'light' : 'dark' });

function apply() {
  document.documentElement.dataset.theme = theme.name;
  showTheme(theme.name);
}

export function switchTheme() {
  theme.name = theme.name === 'dark' ? 'light' : 'dark';
  localStorage.setItem('theme', theme.name);
  apply();
}

apply();
