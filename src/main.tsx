import {lazy, Suspense} from 'react';
import {createRoot} from 'react-dom/client';
import './index.css';
import {startTheme} from './desktop/theme';
// The interface fonts ship inside the app, so nothing is fetched from the internet.
import '@fontsource/plus-jakarta-sans/400.css';
import '@fontsource/plus-jakarta-sans/500.css';
import '@fontsource/plus-jakarta-sans/600.css';
import '@fontsource/plus-jakarta-sans/700.css';
import '@fontsource/sora/600.css';
import '@fontsource/noto-sans-armenian/400.css';
import '@fontsource/noto-sans-armenian/500.css';
import '@fontsource/noto-sans-armenian/600.css';
import '@fontsource/noto-sans-armenian/700.css';

// Lithora is a desktop app: documents are opened, laid out and saved by its Rust engine,
// which only exists inside the Tauri shell. In a plain browser, point people to the installers.
const DesktopApp = lazy(() => import('./desktop/DesktopApp').then((m) => ({default: m.DesktopApp})));
const isDesktop = '__TAURI_INTERNALS__' in window;

if (isDesktop) startTheme();

function BrowserNotice() {
  return (
    <div style={{fontFamily: 'system-ui, sans-serif', maxWidth: 560, margin: '15vh auto', padding: 16, color: '#083B69'}}>
      <h1 style={{fontSize: 24, marginBottom: 12}}>Lithora is a desktop app</h1>
      <p style={{lineHeight: 1.5}}>
        Run it with <code>npm run tauri dev</code>, or download the Windows and Linux installers from{' '}
        <a href="https://github.com/Kisaragi000/Lithora/releases">GitHub Releases</a>.
      </p>
    </div>
  );
}

createRoot(document.getElementById('root')!).render(
  isDesktop ? (
    <Suspense fallback={null}>
      <DesktopApp />
    </Suspense>
  ) : (
    <BrowserNotice />
  ),
);
