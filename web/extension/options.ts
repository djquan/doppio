import '@fontsource-variable/schibsted-grotesk/wght.css';
import '../src/styles/tokens.css';
import '../src/styles/base.css';
import { mount } from 'svelte';
import Options from './Options.svelte';

mount(Options, { target: document.getElementById('app')! });
