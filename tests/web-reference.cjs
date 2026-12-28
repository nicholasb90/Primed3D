// Keep the numerical regression reference pinned when the hosted app is updated.
const {execFileSync} = require('node:child_process');
const reference = '697ee96e95b95dc36bf50244551959faa8b2e457:0.9.3.3.html';
module.exports = execFileSync('git', ['show', reference], {
  cwd: __dirname,
  encoding: 'utf8',
});