// The light must start in the dark, reach the glass before the glass answers, and end at rest.
const assert = require('assert'), { prismTime, turn, place } = require('./light.js');
const a = prismTime(0), hit = prismTime(.42), z = prismTime(prismTime.end);
assert(a.beam < 0 && a.flash === 0 && a.glass === 0 && a.fan === 0 && a.page === 0);
assert(hit.beam > .37 && hit.fan === 0 && hit.camera === 0);
assert(z.beam > .71 && z.inside > 1.6 && z.fan > 1.55 && z.flash < .001);
assert.equal(z.glass, 1); assert.equal(z.camera, 1); assert.equal(z.page, 1);
for (let t = 0; t < 2.4; t += .01) for (const k of ['beam', 'glass', 'inside', 'fan', 'camera', 'page']) assert(prismTime(t + .01)[k] >= prismTime(t)[k], k);
// A flat element must land where the picture plane is: with no turn, exactly at cam + position * scale; a turn keeps the pivot still.
const v = { cam: [100, 50, 800], eye: [1.975, .7, -6.5], piv: [.8, .5, 0], R: turn(0, 0, 0) }, near = (a, b) => assert(Math.abs(a - b) < 1e-6, a + ' ' + b);
let m = place(v, .5, .25, 0, 1 / 800); near(m[12], 500); near(m[13], 250); near(m[0], 1); near(m[5], 1); near(m[3], 0);
m = place({ ...v, R: turn(35, 20, -8) }, .8, .5, 0, 1 / 800); near(m[12], 740); near(m[13], 450);
console.log('ok');
