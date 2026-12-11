import { createContext, useContext, type Dispatch, type SetStateAction } from 'react';
import type { Media, Section } from './catalog';
import type { Profile, State } from './store';

export type Modal = { type: 'categories'; section: Section } |
  { type: 'download'; id: string; scope: 'series' | 'season'; season?: number } |
  { type: 'google' } |
  { type: 'profile' | 'portal'; index?: number };

export interface Session {
  route: string[];
  go: (path: string, replace?: boolean) => void;
  state: State;
  setState: Dispatch<SetStateAction<State>>;
  profile: Profile;
  updateProfile: (change: (profile: Profile) => Profile) => void;
  favorite: (id: string) => void;
  visible: (item: Media) => boolean;
  open: (item: Media) => void;
  start: (item: Media, episode?: string) => void;
  download: (item: Media, id?: string, detail?: string) => void;
  setModal: (modal: Modal | null) => void;
}

export const SessionContext = createContext<Session | null>(null);
export const useSession = () => useContext(SessionContext)!;
export const matches = (title: string, text: string) => title.toLowerCase().includes(text.trim().toLowerCase());
