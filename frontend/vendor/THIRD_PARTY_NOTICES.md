# Third-party assets

The legacy Tauri interface bundles the existing Chart.js dependency locally to avoid downloading executable code at runtime. The minified UMD file is preserved byte-for-byte; no application logic is copied from the mirror project.

- Chart.js 4.5.1, MIT: https://github.com/chartjs/Chart.js/tree/v4.5.1
- Bundled @kurkle/color 0.3.2, MIT: https://github.com/kurkle/color/tree/v0.3.2
- Original npm artifact: `chart.js@4.5.1/dist/chart.umd.min.js`
- Verified mirror: https://github.com/johnnygreco/beacon/blob/713eaf642562e6956d7f3a588888d252098a32fc/internal/assets/static/js/vendor/chart.umd.min.js
- Mirror manifest: https://github.com/johnnygreco/beacon/blob/713eaf642562e6956d7f3a588888d252098a32fc/internal/assets/static/vendor-manifest.json
- Original Git blob: `008464faaecaf20a761739a61da2278be62b4963`
- SHA-256 (mirror manifest, checked by regression): `48444a82d4edcb5bec0f1965faacdde18d9c17db3063d042abada2f705c9f54a`
- SHA-384 SRI (recalculated and independently matched): `sha384-jb8JQMbMoBUzgWatfe6COACi2ljcDdZQ2OxczGA3bGNeWe+6DChMTBJemed7ZnvJ`
- Independent SRI reference: https://github.com/matlab/matlab-agentic-toolkit/blob/main/skills-catalog/matlab-app-building/matlab-build-app/references/uihtml/chartjs-setup.md

No npm install, CDN or network access is required at runtime for this asset. The source map reference in the unchanged vendor file is only for developer tools; the map is not bundled. For upgrades, review the upstream release, provenance, licences, dependency/security changes and both checksums; replace the artifact and update the regression and HTML integrity together.

## Chart.js license

The MIT License (MIT)

Copyright (c) 2014-2024 Chart.js Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## @kurkle/color license

The MIT License (MIT)

Copyright (c) 2018-2021 Jukka Kurkela

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
