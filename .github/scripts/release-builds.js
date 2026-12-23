const shared = [
  /^\.github\/workflows\/(publish|release-checks)\.yml$/,
  /^\.github\/scripts\/release-builds(?:\.test)?\.js$/,
  /^tree-sitter\.json$/,
  /^common\/.*\.h$/,
  /^php(?:_only)?\/src\/(?:scanner\.c$|tree_sitter\/)/,
];

const ecosystems = {
  rust: [...shared, /^Cargo\.(toml|lock)$/, /^bindings\/rust\//],
  node: [...shared, /^package(?:-lock)?\.json$/, /^binding\.gyp$/, /^bindings\/node\//],
  python: [...shared, /^pyproject\.toml$/, /^setup\.py$/, /^bindings\/python\//, /^queries\//],
};

module.exports = function selectReleaseBuilds(files) {
  return Object.fromEntries(
    Object.entries(ecosystems).map(([name, patterns]) => [
      name,
      files === null || files.some(file => patterns.some(pattern => pattern.test(file))),
    ]),
  );
};
