const assert = require('node:assert/strict');
const test = require('node:test');
const selectReleaseBuilds = require('./release-builds.js');

for (const [file, ecosystem] of [
  ['Cargo.toml', 'rust'],
  ['Cargo.lock', 'rust'],
  ['bindings/rust/build.rs', 'rust'],
  ['package.json', 'node'],
  ['package-lock.json', 'node'],
  ['binding.gyp', 'node'],
  ['bindings/node/binding.cc', 'node'],
  ['pyproject.toml', 'python'],
  ['setup.py', 'python'],
  ['bindings/python/tree_sitter_php/binding.c', 'python'],
  ['queries/highlights.scm', 'python'],
]) {
  test(`${file} selects only ${ecosystem}`, () => {
    assert.deepEqual(selectReleaseBuilds([file]), {
      rust: ecosystem === 'rust',
      node: ecosystem === 'node',
      python: ecosystem === 'python',
    });
  });
}

for (const file of [
  '.github/workflows/publish.yml',
  '.github/workflows/release-checks.yml',
  '.github/scripts/release-builds.js',
  '.github/scripts/release-builds.test.js',
  'tree-sitter.json',
  'common/scanner.h',
  'php/src/scanner.c',
  'php_only/src/scanner.c',
  'php/src/tree_sitter/parser.h',
  'php_only/src/tree_sitter/array.h',
]) {
  test(`${file} selects every ecosystem`, () => {
    assert.deepEqual(selectReleaseBuilds([file]), { rust: true, node: true, python: true });
  });
}

test('manual runs select every ecosystem', () => {
  assert.deepEqual(selectReleaseBuilds(null), { rust: true, node: true, python: true });
});

test('grammar-only changes stay on parser CI', () => {
  assert.deepEqual(selectReleaseBuilds([
    'common/define-grammar.js',
    'php/grammar.js',
    'php_only/grammar.js',
    'php/src/parser.c',
    'php/src/grammar.json',
    'php/src/node-types.json',
    'php_only/src/parser.c',
    'test/corpus/expressions.txt',
    '.github/workflows/ci.yml',
  ]), { rust: false, node: false, python: false });
});

test('combined packaging changes select both ecosystems', () => {
  assert.deepEqual(selectReleaseBuilds(['Cargo.lock', 'setup.py']), {
    rust: true, node: false, python: true,
  });
});

test('unrelated and empty changes select nothing', () => {
  for (const files of [[], ['README.md'], ['examples/package.json']]) {
    assert.deepEqual(selectReleaseBuilds(files), { rust: false, node: false, python: false });
  }
});
