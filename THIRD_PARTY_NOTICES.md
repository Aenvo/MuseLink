# Third-party notices

MuseLink itself is licensed under the [MIT License](./LICENSE). This document lists third-party software referenced by or bundled with MuseLink distributions.

## muse-file-bridge

MuseLink's legacy file API is based on the [muse-file-bridge](https://github.com/TTNAN/muse-file-bridge) v0.3 protocol.

MIT License

Copyright (c) 2026 TTNAN

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## voidtools Everything & ES (bundled in Windows release packages)

Official Windows release builds (portable ZIP and NSIS installer) bundle unmodified, Authenticode-signed `Everything.exe` and `es.exe` binaries from [voidtools](https://www.voidtools.com/) under the `everything/` directory alongside their respective license files (`Everything-License.txt` and `ES-License.txt`). Those binaries are not committed to this Git repository and remain governed by their respective upstream licenses.

## Desktop assistance engines (bundled in Windows x64 packages)

Windows x64 release packages include [agent-desktop 1.4.0](https://github.com/vercel-labs/agent-desktop/tree/v1.4.0) under the [Apache License 2.0](https://github.com/vercel-labs/agent-desktop/blob/v1.4.0/LICENSE) and the standalone [Cua Driver 0.73.6](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.73.6) executable and UIA worker under the [MIT license](https://github.com/trycua/cua/blob/cua-driver-rs-v0.73.6/LICENSE.md). The unmodified binaries and upstream licenses are shipped in the desktop-engines directory.
