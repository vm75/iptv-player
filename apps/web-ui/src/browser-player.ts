import type { Aspect, MediaDescriptor, PlayerAdapter, PlayerState } from './contracts';

type AudioTrack = { label: string; language: string; enabled: boolean };
type BrowserVideo = HTMLVideoElement & { audioTracks?: ArrayLike<AudioTrack> & EventTarget };

export function browserPlayer(target: () => HTMLVideoElement | null): PlayerAdapter {
  let notify: Parameters<PlayerAdapter['subscribe']>[0] | undefined;
  let active = 0;
  let cleanup: (() => void) | undefined;
  let aspect: Aspect = 'fit';
  let status: PlayerState['status'] = 'loading';
  let playWhenReady = true;
  let error: string | undefined;

  const emit = (video: BrowserVideo) => {
    const seconds = (value: number) => Number.isFinite(value) ? value * 1000 : 0;
    const { seekable, buffered } = video;
    const seekableRange = seekable.length ? {
      startMs: seconds(seekable.start(0)), endMs: seconds(seekable.end(seekable.length - 1)),
    } : undefined;
    notify?.(active, {
      status, error, playWhenReady, aspect, seekableRange, seekable: !!seekableRange,
      positionMs: seconds(video.currentTime), durationMs: seconds(video.duration),
      bufferedMs: buffered.length ? seconds(buffered.end(buffered.length - 1)) : 0,
      muted: video.muted, rate: video.playbackRate,
      audio: Array.from(video.audioTracks ?? [], (track, index) => ({
        id: String(index), label: track.label || track.language || 'Audio ' + (index + 1), selected: track.enabled,
      })),
      subtitles: Array.from(video.textTracks, (track, index) => ({
        id: String(index), label: track.label || track.language || 'Subtitles ' + (index + 1), selected: track.mode === 'showing',
      })),
    });
  };

  function play(video: BrowserVideo, allowMutedFallback = false) {
    const generation = active;
    playWhenReady = true;
    void video.play().catch((failure: DOMException) => {
      if (active !== generation || failure.name === 'AbortError') return;
      if (failure.name === 'NotAllowedError' && allowMutedFallback && !video.muted) {
        video.muted = true;
        play(video);
        return;
      }
      playWhenReady = false;
      if (failure.name === 'NotAllowedError') status = 'paused';
      else {
        status = 'error';
        error = 'The browser could not play this stream. Check its format, provider access, and HTTPS compatibility.';
      }
      emit(video);
    });
  }

  function load(video: BrowserVideo, media: MediaDescriptor) {
    const listeners = new AbortController();
    const options = { signal: listeners.signal };
    status = 'loading';
    error = undefined;
    playWhenReady = true;
    video.muted = false;
    video.style.objectFit = 'contain';
    aspect = 'fit';

    const update = (next: PlayerState['status']) => () => { status = next; emit(video); };
    video.addEventListener('playing', update('playing'), options);
    video.addEventListener('waiting', () => { if (!video.paused) update('buffering')(); }, options);
    video.addEventListener('pause', () => {
      playWhenReady = false;
      update(video.ended ? 'ended' : 'paused')();
    }, options);
    video.addEventListener('ended', update('ended'), options);
    video.addEventListener('loadedmetadata', () => {
      if (media.resumeMs && video.seekable.length) video.currentTime = Math.min(media.resumeMs / 1000, video.seekable.end(video.seekable.length - 1));
      emit(video);
    }, options);
    video.addEventListener('error', () => {
      playWhenReady = false;
      error = 'The browser could not play this stream. Check its format, provider access, and HTTPS compatibility.';
      update('error')();
    }, options);
    for (const type of ['timeupdate', 'volumechange', 'ratechange', 'progress', 'durationchange', 'seeked']) {
      video.addEventListener(type, () => emit(video), options);
    }
    video.textTracks.addEventListener('change', () => emit(video), options);
    video.audioTracks?.addEventListener('change', () => emit(video), options);
    let hls: import('hls.js').default | undefined;
    cleanup = () => {
      listeners.abort();
      hls?.destroy();
      video.pause();
      video.removeAttribute('src');
      video.load();
    };
    emit(video);
    if (media.kind === 'hls' && !video.canPlayType('application/vnd.apple.mpegurl')) {
      void import('hls.js').then(({ default: Hls }) => {
        if (listeners.signal.aborted) return;
        if (!Hls.isSupported()) throw new Error();
        hls = new Hls({ enableWorker: false });
        hls.on(Hls.Events.ERROR, (_, failure) => {
          if (!failure.fatal || listeners.signal.aborted) return;
          playWhenReady = false;
          error = 'The browser could not play this HLS stream (' + failure.details + ').';
          update('error')();
        });
        hls.on(Hls.Events.MANIFEST_PARSED, () => play(video, !media.onDemand));
        hls.loadSource(media.url);
        hls.attachMedia(video);
      }).catch(() => {
        if (listeners.signal.aborted) return;
        error = 'HLS playback is unavailable in this browser.';
        update('error')();
      });
    } else {
      video.src = media.url;
      play(video, !media.onDemand);
    }
  }

  return {
    subscribe(listener) {
      notify = listener;
      return () => { if (notify === listener) notify = undefined; };
    },
    send(generation, command) {
      const video: BrowserVideo | null = target();
      if (command.type === 'load' && video) {
        cleanup?.();
        active = generation;
        load(video, command.media);
      } else if (active === generation) {
        // Disposal must release detached elements too, after React clears the ref.
        if (command.type === 'dispose' || command.type === 'stop') {
          cleanup?.();
          cleanup = undefined;
          active = 0;
          return;
        }
        if (!video) return;
        switch (command.type) {
          case 'play': play(video); break;
          case 'pause': video.pause(); break;
          case 'seekTo':
          case 'seekBy': {
            if (!video.seekable.length) break;
            const target = (command.type === 'seekTo' ? 0 : video.currentTime) + command.value / 1000;
            video.currentTime = Math.max(video.seekable.start(0), Math.min(target, video.seekable.end(video.seekable.length - 1)));
            break;
          }
          case 'setMute': video.muted = command.value; break;
          case 'setRate': video.playbackRate = command.value; break;
          case 'setVolume': video.volume = command.value; break;
          case 'setAspect':
            aspect = command.value;
            video.style.objectFit = aspect === 'fit' ? 'contain' : aspect === 'fill' ? 'fill' : 'cover';
            break;
          case 'selectSubtitleTrack':
            Array.from(video.textTracks).forEach((track, index) => {
              track.mode = String(index) === command.id ? 'showing' : 'disabled';
            });
            break;
          case 'selectAudioTrack':
            Array.from(video.audioTracks ?? []).forEach((track, index) => { track.enabled = String(index) === (command.id ?? '0'); });
            break;
          default: return;
        }
        emit(video);
      }
    },
  };
}
