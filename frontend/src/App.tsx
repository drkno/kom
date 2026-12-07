import React from 'react';
import { Navigate, Route, Routes, useLocation } from 'react-router';
import { loadToday } from './api';
import useNow from './api/useNow.tsx';
import ErrorBoundary from './common/ErrorBoundary.tsx';
import SkyBand, { MiniNow } from './shell/SkyBand.tsx';
import TodayHero from './todaytab/TodayHero.tsx';
import TodayTab from './todaytab/index.tsx';
import PastTab from './pasttab/index.tsx';
import RadarTab from './radartab/index.tsx';
import StatsTab from './statstab/index.tsx';
import Loading from './common/Loading.tsx';
import { sceneFor } from './util/weather.tsx';
import { useSite } from './api/site.tsx';

const App: React.FC = () => {
    // Advances every few minutes so every tab refreshes itself while left open.
    const now = useNow();
    const site = useSite();
    const result = loadToday(now);
    const today = result.loading ? undefined : result.value;
    const scene = sceneFor(today);
    const { pathname } = useLocation();
    const onToday = pathname === '/';

    return (
        <>
            <SkyBand scene={scene}>
                {onToday && today ? <TodayHero today={today} scene={scene} /> : <MiniNow today={today} scene={scene} />}
            </SkyBand>
            <main className="page">
                <ErrorBoundary resetKey={pathname}>
                    <Routes>
                        <Route path="/" element={today ? <TodayTab today={today} now={now} /> : <Loading label="Loading current conditions" />} />
                        <Route path="/past" element={<PastTab now={now} />} />
                        {site.radar && <Route path="/radar" element={<RadarTab today={today} radarName={site.radar.name} />} />}
                        <Route path="/stats" element={<StatsTab />} />
                        <Route path="*" element={<Navigate to="/" replace />} />
                    </Routes>
                </ErrorBoundary>
            </main>
        </>
    );
};

export default App;
