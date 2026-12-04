import React from 'react';
import { Navigate, Route, Routes, useLocation } from 'react-router';
import { loadToday } from './api';
import SkyBand, { MiniNow } from './shell/SkyBand.tsx';
import TodayHero from './todaytab/TodayHero.tsx';
import TodayTab from './todaytab/index.tsx';
import PastTab from './pasttab/index.tsx';
import RadarTab from './radartab/index.tsx';
import StatsTab from './statstab/index.tsx';
import Loading from './common/Loading.tsx';
import { sceneFor } from './util/weather.tsx';

const App: React.FC = () => {
    const result = loadToday();
    const today = result.loading ? undefined : result.value;
    const scene = sceneFor(today);
    const onToday = useLocation().pathname === '/';

    return (
        <>
            <SkyBand scene={scene}>
                {onToday && today ? <TodayHero today={today} scene={scene} /> : <MiniNow today={today} scene={scene} />}
            </SkyBand>
            <main className="page">
                <Routes>
                    <Route path="/" element={today ? <TodayTab today={today} /> : <Loading label="Loading current conditions" />} />
                    <Route path="/past" element={<PastTab />} />
                    <Route path="/radar" element={<RadarTab today={today} />} />
                    <Route path="/stats" element={<StatsTab />} />
                    <Route path="*" element={<Navigate to="/" replace />} />
                </Routes>
            </main>
        </>
    );
};

export default App;
