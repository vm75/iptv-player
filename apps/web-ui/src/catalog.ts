import { data } from './data';

export type { Kind, Media, Section } from './media';
export const { movies, series, channels, videos, groups, excludedDefaults, sections, subscriptions, recentChannels, recorded, times, episodes } = data.catalog();
export const media = [...movies, ...series, ...channels, ...videos];
export const getMedia = (id: string) => media.find(item => item.id === id) ?? movies[0];

export function clock(seconds: number) {
  const whole = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(whole / 60);
  const suffix = String(whole % 60).padStart(2, '0');
  return minutes < 60 ? `${minutes}:${suffix}` : `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}:${suffix}`;
}
