# Changelog

## [0.7.0](https://github.com/dimensionalpocket/average-record/compare/0.6.0...0.7.0) (2026-12-15)


### Features

* add named belongs_to associations with query includes ([7678f6c](https://github.com/dimensionalpocket/average-record/commit/7678f6c56551f92f2ea6773dcae95e677242cf1b))

## [0.6.0](https://github.com/dimensionalpocket/average-record/compare/0.5.0...0.6.0) (2026-12-15)


### ⚠ BREAKING CHANGES

* add typed JSON columns and fallible model value conversion

### Features

* add typed JSON columns and fallible model value conversion ([76c13e2](https://github.com/dimensionalpocket/average-record/commit/76c13e2d5c94e9fe06327e093e021f90714d0f04))

## [0.5.0](https://github.com/dimensionalpocket/average-record/compare/0.4.0...0.5.0) (2026-11-02)


### ⚠ BREAKING CHANGES

* code-based validation errors replace messages

### Features

* code-based validation errors replace messages ([e964545](https://github.com/dimensionalpocket/average-record/commit/e964545cb507595d92e99b528d3f0590ae8c1486))

## [0.4.0](https://github.com/dimensionalpocket/average-record/compare/0.3.0...0.4.0) (2026-11-02)


### Features

* configurable timestamps with epoch-millisecond support ([703c8b3](https://github.com/dimensionalpocket/average-record/commit/703c8b346116e915b4108c42aa7036127057c5b6))

## [0.3.0](https://github.com/dimensionalpocket/average-record/compare/0.2.0...0.3.0) (2026-11-02)


### Features

* relax dependency version constraints for library consumers ([85e81d0](https://github.com/dimensionalpocket/average-record/commit/85e81d09f961d8afa59e3aa373f6aae84166f37b))

## [0.2.0](https://github.com/dimensionalpocket/average-record/compare/0.1.0...0.2.0) (2026-11-01)


### ⚠ BREAKING CHANGES

* primary keys are `i64`, not `Option<i64>`. Replace `None` with `0` and `Some(id)` with `id`.

### Features

* primary keys are non-optional (0 means new) ([6505c74](https://github.com/dimensionalpocket/average-record/commit/6505c741df86aa682c416ec93eb84aa89004ef8d))

## 0.1.0 (2026-11-01)


### Features

* initial release ([a9b9bae](https://github.com/dimensionalpocket/average-record/commit/a9b9bae44e8269923f7068e753416ccee95bbf08))


### Bug Fixes

* run Bun tests, type check and formatter check in CI ([2e713f4](https://github.com/dimensionalpocket/average-record/commit/2e713f449c0ab6ce906869274d8347cff41ab3b0))
