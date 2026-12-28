// The same promises as the tests in crates/powertools/src/cursor_blur.rs. Run: node site/pointer-blur.test.mjs
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
const { ghosts, positionAt, SET } = createRequire(import.meta.url)('./pointer-blur.js');
const straight = step => Array.from({ length: 40 }, (_, i) => ({ at: i * 4, x: i * step, y: 0 }));
const now = 39 * 4;

const fast = ghosts(straight(12), now, SET, 1, 12);
assert(fast.length > 2 && fast.every(g => g.x < 39 * 12), 'the blur lies behind the pointer');
assert(fast.every((g, i) => !i || (g.x >= fast[i - 1].x && g.alpha >= fast[i - 1].alpha)), 'and fades away from it');
assert.equal(ghosts(straight(.5), now, SET, 1, 12).length, 0, 'a slow mouse has no blur');
assert.equal(ghosts(straight(0), now, SET, 1, 12).length, 0, 'a resting mouse has no blur');
const wild = ghosts(straight(150), now, SET, 1, 12);
assert(wild.length <= 900 && 39 * 150 - wild[0].x <= 481, 'a wild flick stays within the limits');
assert(fast.every((g, i) => !i || g.x - fast[i - 1].x <= .75), 'the copies touch each other, so the trail has no steps');
const uneven = ghosts([0, 1, 9, 10, 11, 19, 20, 28, 30, 38, 40].map(t => ({ at: t, x: Math.round(t / 10) * 40, y: 0 })), 40, SET, 1, 12);
assert(uneven.length > 50 && uneven.every((g, i) => !i || Math.abs(g.x - uneven[i - 1].x) <= .75), 'uneven reports leave no clumps or gaps');
const stop = [0, 10, 20, 20, 20].map((x, i) => ({ at: i * 4, x, y: 0 }));
for (let t = 0; t <= 16; t += .5) assert(positionAt(stop, t)[0] <= 20, 'the curve does not run past a stop');
console.log('ok');
