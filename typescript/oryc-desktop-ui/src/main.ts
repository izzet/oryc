import './lib/polyfills';
import { mount } from 'svelte';
import App from './App.svelte';
import { keepCoverage } from './lib/coverage';
import './styles/tokens.css';
import './styles/app.css';
mount(App, { target: document.getElementById('app')! });
keepCoverage();
