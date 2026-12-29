const a = require('assert'), { dockSize, tabLayout, calc } = require('./shell.js');
a.equal(dockSize(0, 54, 90, 170, 1), 90); a.equal(dockSize(85, 54, 90, 170, 1), 72); a.equal(dockSize(170, 54, 90, 170, 1), 54);
for (let at = 0; at <= 4; at += .1) { const t = tabLayout(294, at, [80, 90, 100, 400, 60]); a(Math.abs(t.widths.reduce((x, y) => x + y) - 294) < .01); a(Math.min(...t.widths) >= 31.99); }
for (const [q, v] of [['12*8', 96], ['2+2*2', 6], ['(2+2)*2', 8], ['2^3^2', 512], ['-3+5', 2], ['1/0', null], ['0.1+0.2', .3], ['7', null], ['2+', null], ['alert(1)', null], ['paint', null]]) a.strictEqual(calc(q), v, q);
console.log('ok');
