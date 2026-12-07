import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router';
import '@fontsource-variable/inter';
import '@fontsource-variable/space-grotesk';
import './styles.css';
import App from './App.tsx';
import { loadSite, SiteContext } from './api/site.tsx';
import { setZone } from './util/weather.tsx';

// Site settings (place name, rooms, radar) rarely change, so load them once
// before the first render rather than threading a loading state everywhere.
const site = await loadSite();
setZone(site.timezone);
if (site.name) {
    document.title = `${site.name} | ${document.title}`;
}

createRoot(document.getElementById('root')!).render(
    <StrictMode>
        <SiteContext value={site}>
            <BrowserRouter>
                <App />
            </BrowserRouter>
        </SiteContext>
    </StrictMode>,
);
