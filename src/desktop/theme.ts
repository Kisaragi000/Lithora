/**
 * Light or dark: the choice in Settings ("system" follows the computer), and whether the pages
 * are dark too. It is kept on this computer and shared by all of Lithora's windows. The colors
 * themselves are in index.css, which goes by the attributes set here on <html>.
 */
import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';

export type ThemeChoice = 'system' | 'light' | 'dark';
export const THEME_CHOICES: ThemeChoice[] = ['system', 'light', 'dark'];

const THEME_KEY = 'lithora_theme';
const PAGES_KEY = 'lithora_dark_pages';

export interface Theme {
  choice: ThemeChoice;
  /** What the choice comes to now. */
  dark: boolean;
  /** Dark pages, when the theme is dark. */
  darkPages: boolean;
}

const system = window.matchMedia('(prefers-color-scheme: dark)');

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function load(): Theme {
  const kept = read(THEME_KEY) as ThemeChoice;
  const choice = THEME_CHOICES.includes(kept) ? kept : 'system';
  return { choice, dark: choice === 'dark' || (choice === 'system' && system.matches), darkPages: read(PAGES_KEY) === 'on' };
}

let theme = load();
const listeners = new Set<() => void>();

function show() {
  const html = document.documentElement;
  html.dataset.theme = theme.dark ? 'dark' : 'light';
  html.dataset.pages = theme.darkPages ? 'dark' : 'light';
}

function refresh() {
  const was = theme;
  theme = load();
  show();
  if (theme.choice !== was.choice || theme.dark !== was.dark) tellWindow();
  listeners.forEach((l) => l());
}

/** The window's own frame, and the system's file dialogs, go by it too. */
function tellWindow() {
  void invoke('window_theme', { choice: theme.choice, dark: theme.dark }).catch(() => {});
}

/** Before anything is drawn, so that the window doesn't flash white. */
export function startTheme() {
  show();
  tellWindow();
  system.addEventListener('change', refresh);
  // Changed in another of Lithora's windows.
  window.addEventListener('storage', (e) => {
    if (e.key === THEME_KEY || e.key === PAGES_KEY) refresh();
  });
}

function keep(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* storage unavailable */
  }
  refresh();
}

export const setTheme = (choice: ThemeChoice) => keep(THEME_KEY, choice);
export const setDarkPages = (on: boolean) => keep(PAGES_KEY, on ? 'on' : 'off');

export function useTheme(): Theme {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => theme,
  );
}
