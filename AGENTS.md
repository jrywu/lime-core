# Rules for work in lime-core

## Filters of words

- **User runtime:** no screening and no filtering of words. Only the key mapping before the search and the 繁簡 conversion after it are permitted.
- **Database build:** a filter is permitted only if [docs/BUILD_FILTERS.md](docs/BUILD_FILTERS.md) lists it. The entry says what the filter leaves out, how many, why, and why it is necessary.
- Remove a filter that has no clear need.
- A filter that is not in the list does not go into a release.
- If you add, change, or remove a filter, change `docs/BUILD_FILTERS.md` and `docs/BUILD_FILTERS_EN.md` in the same commit. Count the numbers again.
- A list that a filter uses is public together with its script. For names of private persons, give only the rule and the number.
- In a build script, name each filter in a comment, for example `# FILTER M-01`. After a change of a build script, read the change and run `python tests/test_build_filters.py --accept`. If the change has no new filter, add the reason: `--accept scripts/build_x.py="<reason>"`. The test fails until then. A new script or a new data file also needs this step.
