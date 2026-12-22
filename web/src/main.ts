import '@fontsource-variable/literata/wght.css';
import '@fontsource-variable/literata/wght-italic.css';
import '@fontsource-variable/schibsted-grotesk/wght.css';
import './styles/tokens.css';
import './styles/base.css';
import './styles/prose.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { initPrefs } from './app/prefs.ts';
import { go, shareToRoute, startRouter, hrefFor } from './app/router.ts';

initPrefs();

const shared = shareToRoute(location.search);
if (location.search) history.replaceState(null, '', location.pathname + location.hash);
startRouter();
if (shared) go(hrefFor(shared), { replace: true });

mount(App, { target: document.getElementById('app')! });
