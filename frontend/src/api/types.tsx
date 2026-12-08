/** One extra room's reading for an hour (see `/api/site` for the list). */
export interface RoomReading {
  tempc?: number;
  humidity?: number;
}

/** One extra room today: its latest reading and the day's range. */
export interface RoomToday extends RoomReading {
  /** When the latest reading was taken. */
  time?: string;
  mintemp?: number;
  maxtemp?: number;
}

export interface HourRecord {
  time: string; // ISO string
  tempc?: number;
  tempinc?: number;
  humidity?: number;
  humidityin?: number;
  windspeedkph?: number;
  /** Strongest gust (in an hour: its peak). */
  windgustkph?: number;
  /** An hour's mean gust: how gusty it typically was. */
  windgustmeankph?: number;
  winddir?: number;
  rainratemm?: number;
  totalrainmm?: number;
  uv?: number;
  solarradiation?: number;
  feelslike?: number;
  feelslikein?: number;
  /** Highest and lowest outdoor temperature reading in the hour. */
  tempcmax?: number;
  tempcmin?: number;
  /** Highest UV index reading in the hour. */
  uvmax?: number;
  /** Highest rain rate reading in the hour. */
  peakrainratemm?: number;
  /** Extra rooms by name; absent when there are none. */
  rooms?: Record<string, RoomReading>;
}

export interface TodayData extends Omit<HourRecord, 'rooms'> {
  rooms?: Record<string, RoomToday>;
  mintemp?: number;
  maxtemp?: number;
  mintempin?: number;
  maxtempin?: number;
  sunrise?: string;
  sunset?: string;
  maxuv?: number;
}

export interface MonthRecord {
  time: string,
  humidity: number,
  humidity_absolute_max: number,
  humidity_absolute_min: number,
  humidity_mean_max: number,
  humidity_mean_min: number,
  humidityin: number,
  humidityin_absolute_max: number,
  humidityin_absolute_min: number,
  humidityin_mean_max: number,
  humidityin_mean_min: number,
  solarradiation: number,
  solarradiation_absolute_max: number,
  solarradiation_absolute_min: number,
  solarradiation_mean_max: number,
  solarradiation_mean_min: number,
  tempc: number,
  tempc_absolute_max: number,
  tempc_absolute_min: number,
  tempc_mean_max: number,
  tempc_mean_min: number,
  tempinc: number,
  tempinc_absolute_max: number,
  tempinc_absolute_min: number,
  tempinc_mean_max: number,
  tempinc_mean_min: number,
  totalrainmm: number,
  uv_absolute: number,
  uv_mean: number,
  raindayscount: number,
  /** The local day (as the instant it began) of the month's record high. */
  tempc_absolute_max_day?: string,
  /** The local day of the month's record low. */
  tempc_absolute_min_day?: string,
  /** The month's wettest local day, and its rain. */
  rain_max_day?: string,
  rain_max_day_mm?: number,
}

export type LoadingOrValue<T> = {
    loading: true;
} | {
    loading: false;
    value: T;
}
