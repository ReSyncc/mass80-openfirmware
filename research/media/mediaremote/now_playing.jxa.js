// osascript -l JavaScript now_playing.jxa.js [show]
// Reads now-playing through MediaRemote's ObjC MRNowPlayingRequest class from inside /usr/bin/osascript
// (an Apple platform binary). No Apple Events are sent, so no Automation consent is involved.
// Prints one JSON object; string values are replaced by their length unless "show" is given.
ObjC.import('Foundation');
function run(argv) {
  const show = argv.length > 0 && argv[0] === 'show';
  const t0 = $.NSDate.date;
  const bundle = $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/');
  if (!bundle.load) return JSON.stringify({error: 'MediaRemote did not load'});
  const R = $.NSClassFromString('MRNowPlayingRequest');
  if (R.isNil()) return JSON.stringify({error: 'MRNowPlayingRequest missing'});
  const out = {host: 'osascript', isPlaying: !!R.localIsPlaying};
  const path = R.localNowPlayingPlayerPath;
  if (!path.isNil() && !path.client.isNil()) {
    out.bundleId = ObjC.unwrap(path.client.bundleIdentifier) || null;
    out.displayName = ObjC.unwrap(path.client.displayName) || null;
  }
  const item = R.localNowPlayingItem;
  if (!item.isNil()) {
    const info = item.nowPlayingInfo;
    if (!info.isNil()) {
      const keys = ObjC.deepUnwrap(info.allKeys) || [];
      out.info = {};
      keys.forEach(function (k) {
        const v = info.objectForKey(k);
        let u;
        try { u = ObjC.deepUnwrap(v); } catch (e) { u = '<' + ObjC.unwrap(v.className) + '>'; }
        if (typeof u === 'string' && !show) u = '<string ' + u.length + ' chars>';
        if (u instanceof Date) u = u.toISOString();
        out.info[k.replace('kMRMediaRemoteNowPlayingInfo', '')] = u;
      });
    }
  }
  out.ms = Math.round(-t0.timeIntervalSinceNow * 1000);
  return JSON.stringify(out, null, 1);
}
