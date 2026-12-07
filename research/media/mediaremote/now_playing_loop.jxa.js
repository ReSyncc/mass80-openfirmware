// osascript -l JavaScript now_playing_loop.jxa.js <seconds> [interval]
// The JXA route kept alive: one osascript process polls MRNowPlayingRequest every <interval> seconds
// (default 1) and prints a line only when the state changes. JXA cannot receive MediaRemote's
// notifications (they need a compiled block), so polling is the only option here. For cost measurement.
ObjC.import('Foundation');
function run(argv) {
  const secs = Number(argv[0] || 60), every = Number(argv[1] || 1);
  $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/').load;
  const R = $.NSClassFromString('MRNowPlayingRequest');
  let last = '';
  const out = $.NSFileHandle.fileHandleWithStandardOutput;
  for (let t = 0; t < secs; t += every) {
    const item = R.localNowPlayingItem;
    let s = 'none';
    if (!item.isNil() && !item.nowPlayingInfo.isNil()) {
      const i = item.nowPlayingInfo;
      s = [R.localIsPlaying, ObjC.unwrap(i.objectForKey('kMRMediaRemoteNowPlayingInfoTitle')),
           ObjC.unwrap(i.objectForKey('kMRMediaRemoteNowPlayingInfoElapsedTime'))].join('|');
    }
    if (s !== last) { out.writeData($(s.length + ' chars changed\n').dataUsingEncoding($.NSUTF8StringEncoding)); last = s; }
    delay(every);
  }
}
