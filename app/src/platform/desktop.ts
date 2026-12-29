// What the window needs from the desktop app. The web version has the same in
// web.ts, and the build chooses one of them as `$platform`.
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { save } from '@tauri-apps/plugin-dialog';

export { Channel, invoke } from '@tauri-apps/api/core';
export { open, save } from '@tauri-apps/plugin-dialog';

/** Whether this is the version for browsers. */
export const web: boolean = false;

/** Runs a command of the engine (crates/zds-commands). */
export const engine = <T>(name: string, given: Record<string, unknown> = {}) => invoke<T>('engine', { name, arguments: given });

/** Steps finished, and expected so far. */
export const progress = () => invoke<[number, number]>('progress');
export const cancel = () => invoke<void>('cancel');
export const openManual = () => invoke<void>('open_manual');

/** Asks where to keep a new project. */
export const saveProject = (title: string, name: string) => save({ title, defaultPath: name, filters: [{ name: 'ZDS project', extensions: ['gpkg'] }] });

/** Projects are ordinary files here, so there is nothing for the window to keep. */
export interface Kept { path: string; bytes: number; changed: number }
export const keptProjects = async (): Promise<Kept[]> => [];
export const removeKept = async (_: string) => {};
export const whenNotKept = (_: (problem: string) => void) => {};

/** Lets the title bar follow the colours, where the system allows it. */
export const showTheme = (theme: 'dark' | 'light') => void getCurrentWindow().setTheme(theme).catch(() => {});

/** Nothing has to be ready before the window appears. */
export const prepare = async () => {};
