import { apiUrl } from './site.tsx';
import { Temporal } from 'temporal-polyfill';
import { normaliseTodayData } from './normalise.tsx';
import type { LoadingOrValue, TodayData } from './types.tsx';
import useApi from './useApi.tsx';

const todayAt = (hour: number): string =>
    Temporal.Now.zonedDateTimeISO().startOfDay().add({ hours: hour }).toInstant().toString();

const mockValuesForTesting: TodayData = {
  time: new Date().toISOString(),
  tempc: 20,
  tempinc: 22,
  humidity: 50,
  humidityin: 55,
  windspeedkph: 10,
  windgustkph: 15,
  winddir: 0.0,
  rainratemm: 0,
  totalrainmm: 0,
  uv: 4,
  mintemp: 18,
  maxtemp: 22,
  mintempin: 19,
  maxtempin: 23,
  sunrise: todayAt(6),
  sunset: todayAt(18),
  maxuv: 6,
  feelslike: 21,
  feelslikein: 24,
  rooms: { 'Living room': { tempc: 23, mintemp: 21, maxtemp: 25, time: new Date().toISOString() } },
};

const loadToday = async(): Promise<TodayData> => {
    const response = await fetch(apiUrl('/api/today'));
    if (!response.ok) {
        throw new Error(`Today data request failed: ${response.status}`);
    }
    return normaliseTodayData(await response.json());
};

/** Reloads whenever `now` advances, keeping the last reading on screen meanwhile. */
const useTodayApi = (now: Temporal.Instant): LoadingOrValue<TodayData> =>
    useApi({ at: now.toString() }, null, mockValuesForTesting, loadToday, 'today');

export default useTodayApi;
