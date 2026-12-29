import type { Link } from './api';

/** What the map needs while links are edited on it. */
export interface LinkEditor {
  mode: 'add' | 'delete';
  links: Link[];
  /** The first area of a new link. */
  first: number | null;
  /** An area was clicked, or empty ground. */
  onarea: (area: number | null) => void;
  /** A link was clicked. */
  onlink: (link: Link) => void;
}
