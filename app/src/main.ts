import { mount } from 'svelte';
import './app.css';
import App from './App.svelte';
import { prepare } from '$platform';

prepare().then(() => mount(App, { target: document.getElementById('app')! }));
