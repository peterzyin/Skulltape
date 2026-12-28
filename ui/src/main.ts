import '@fontsource/inter/latin-400.css';
import '@fontsource/inter/latin-500.css';
import '@fontsource/inter/latin-600.css';
import '@fontsource/jetbrains-mono/latin-400.css';
import '@fontsource/jetbrains-mono/latin-500.css';
import { mount } from 'svelte';
import './app.css';
import { app } from './lib/app.svelte';
import { colors } from './lib/colors.svelte';
import AboutWindow from './windows/AboutWindow.svelte';
import MainWindow from './windows/MainWindow.svelte';
import NoteWindow from './windows/NoteWindow.svelte';
import SettingsWindow from './windows/SettingsWindow.svelte';

// Before anything is drawn.
colors.follow();

const name = new URLSearchParams(location.search).get('window');
if (!name) void app.start();

const page = { settings: SettingsWindow, about: AboutWindow, note: NoteWindow }[name ?? ''] ?? MainWindow;
mount(page, { target: document.querySelector('#app')! });

// The settings window leads.
if (name !== 'settings') addEventListener('storage', () => colors.follow());

// Like any program: no browser menu.
addEventListener('contextmenu', (e) => e.preventDefault());
