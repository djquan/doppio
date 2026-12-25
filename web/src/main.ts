import '@fontsource-variable/literata/wght.css';
import '@fontsource-variable/literata/wght-italic.css';
import '@fontsource-variable/schibsted-grotesk/wght.css';
import './styles/tokens.css';
import './styles/base.css';
import './styles/prose.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { initPrefs } from './app/prefs.ts';
import { openFiles, openShared } from './app/dialogs.ts';
import { startRouter } from './app/router.ts';
import { sharedFiles, sharedPage } from './app/share.ts';

initPrefs();

const search = location.search;
const shared = sharedPage(search);
if (shared) openShared(shared);
void sharedFiles(search).then((files) => {
  if (files && location.search === search) openFiles(files, true);
});
startRouter();

mount(App, { target: document.getElementById('app')! });
