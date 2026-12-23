import '@fontsource-variable/schibsted-grotesk/wght.css';
import '../src/styles/tokens.css';
import '../src/styles/base.css';
import { mount } from 'svelte';
import Popup from './Popup.svelte';

mount(Popup, { target: document.getElementById('app')! });
