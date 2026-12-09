export type Section = 'Live TV' | 'Movies' | 'TV Series';
export type Kind = Section | 'YouTube';
export interface Media {
  id: string;
  title: string;
  kind: Kind;
  color: string;
  meta: string;
  category: string;
  seconds?: number;
  artwork?: string;
  fallbackArtwork?: string;
  logo?: string;
  catchup?: boolean;
}
