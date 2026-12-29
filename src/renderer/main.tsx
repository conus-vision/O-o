import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { ComposerApp } from './ComposerApp';
import { PopupApp } from './PopupApp';
import './styles.css';

const view =
  typeof window !== 'undefined'
    ? new URLSearchParams(window.location.search).get('view')
    : null;

if (view === 'popup' || view === 'about') {
  document.documentElement.classList.add('popup-mode');
} else if (view === 'composer') {
  document.documentElement.classList.add('composer-mode');
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {view === 'popup' ? <PopupApp /> : view === 'composer' ? <ComposerApp /> : <App aboutOnly={view === 'about'} />}
  </StrictMode>
);
