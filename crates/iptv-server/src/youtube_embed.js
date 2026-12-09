// This code runs only on the separately configured player origin. It never receives
// a Media Player grant, Google OAuth token, profile ID or server API transport.
'use strict';
(() => {
  const parentOrigin = document.querySelector('meta[name="app-origin"]').content;
  const query = new URLSearchParams(location.search);
  const id = query.get('v') || '';
  const session = query.get('session') || '';
  const start = Number(query.get('start') || 0);
  if (parent === window || !/^[A-Za-z0-9_-]{11}$/.test(id) ||
      !/^[a-f0-9-]{36}$/.test(session) || !Number.isInteger(start) || start < 0 || start > 604800) return;
  const send = (value) => parent.postMessage({ type: 'youtube-player', session, ...value }, parentOrigin);
  let player, ready = false, state = 'loading';
  const sample = () => {
    if (!ready) return;
    try {
      const positionMs = Math.max(0, Math.floor(player.getCurrentTime() * 1000));
      const durationMs = Math.max(0, Math.floor(player.getDuration() * 1000));
      if (Number.isFinite(positionMs) && Number.isFinite(durationMs)) send({status:state, positionMs, durationMs});
    } catch { /* Player is not ready or is being destroyed. */ }
  };
  window.onYouTubeIframeAPIReady = () => {
    player = new YT.Player('player', {
      videoId: id, width: '100%', height: '100%',
      playerVars: { origin: location.origin, autoplay: 0, playsinline: 1, start, controls: 1 },
      events: {
        onReady: () => { ready = true; state = 'ready'; send({ status: 'ready', positionMs: 0, durationMs: 0 }); },
        onStateChange: (event) => {
          state = ({[-1]:'loading',0:'ended',1:'playing',2:'paused',3:'buffering',5:'ready'})[event.data] || 'loading';
          sample();
        },
        onError: (event) => { send({status:'error',code:Number(event.data)}); }
      }
    });
  };
  const script = document.createElement('script');
  script.src = 'https://www.youtube.com/iframe_api';
  script.onerror = () => send({status:'error',code:0});
  document.head.appendChild(script);
  const timer = setInterval(sample,1000);
  window.addEventListener('pagehide', () => { clearInterval(timer); try { player?.destroy(); } catch {} }, {once:true});
})();
