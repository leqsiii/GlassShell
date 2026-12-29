// Run: node site/music.test.cjs
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path');
globalThis.BEAT = new Function(fs.readFileSync(path.join(__dirname, 'beat.js'), 'utf8') + ';return BEAT')();
const { beatAt } = require('./music.js');
let beats = 0, was = 0;
for (let t = 0; t < BEAT.len; t += .02) {
  const { beat, bars } = beatAt(t);
  assert(bars.length === 28 && [beat, ...bars].every(v => v >= 0 && v <= 1), 'levels stay in range at ' + t);
  if (beat > .45 && was <= .45) beats++;
  was = beat;
}
assert(beats >= 50 && beats <= 70, `about one hit per beat of the song (64), got ${beats}`);
assert(Math.abs(beatAt(1).beat - beatAt(1 + BEAT.len * 3).beat) < 1e-6, 'the loop repeats');
console.log('ok');
