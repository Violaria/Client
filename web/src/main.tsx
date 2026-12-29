import { createRoot } from 'react-dom/client';
import { App } from './app/App.tsx';
import { Api } from './api.ts';
import './style.css';
import { applyTheme, storedTheme } from './app/theme.ts';
applyTheme(storedTheme(), false);
const root = document.getElementById('root');
if (!root) throw Error('Missing application root');
createRoot(root).render(<App api={new Api()} />);
