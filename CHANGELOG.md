# Changelog

## [0.5.1](https://github.com/izzet/oryc/compare/v0.5.0...v0.5.1) (2027-01-02)


### Bug Fixes

* keep the last zoom and page when a file is reopened right away ([bbd7e73](https://github.com/izzet/oryc/commit/bbd7e734eb112483aa45e36484c93f6a38a34eac))


### Performance Improvements

* open local files faster ([9311a69](https://github.com/izzet/oryc/commit/9311a697453ff5e67517a97a2950602ee23bfd9f))

## [0.5.0](https://github.com/izzet/oryc/compare/v0.4.0...v0.5.0) (2027-01-01)


### Features

* **images:** open SVG files, sharp at every zoom, and show them in Markdown ([3463349](https://github.com/izzet/oryc/commit/34633496a88eea5524a741648d16d6a4b1f554e6))
* open Mermaid files (.mmd), and name the line when one has a mistake ([c73b0fd](https://github.com/izzet/oryc/commit/c73b0fd7bcd26c905b859b11e814ac821d9a6b3a))


### Bug Fixes

* **bridge:** ignore the denied read while the bridge file is deleted ([0630ee4](https://github.com/izzet/oryc/commit/0630ee43d4b732f6c953dedcbe2b025a84dc776b))
* **bridge:** say why WSL can't connect, such as a missing distribution ([791752d](https://github.com/izzet/oryc/commit/791752db12033fa9ca1601647527fc3b2a51638e))
* **bridge:** wait for the previous bridge to close before starting ([ab6884e](https://github.com/izzet/oryc/commit/ab6884ec34ce1ef7139689e18e93ad9cdfedbb84))
* **images:** stop calling images and Markdown files PDFs in the status ([24588ea](https://github.com/izzet/oryc/commit/24588eabf7ddc546414fc7e71d98558e27af1b7f))
* stop showing an error after a broken file is changed back ([52dcb84](https://github.com/izzet/oryc/commit/52dcb84debc6872847e8941c85d2f477dd83b064))

## [0.4.0](https://github.com/izzet/oryc/compare/v0.3.0...v0.4.0) (2026-12-31)


### ⚠ BREAKING CHANGES

* oryc wait --id ID --ready is now oryc inspect --id ID --wait. Update the Oryc skill if your agent uses an installed copy.

### Features

* **bridge:** start the bridge on use instead of at sign-in ([1076242](https://github.com/izzet/oryc/commit/107624273ed77a26714c48164bd9dfdefcbf01e4))
* **comments:** move a comment to new text or a new region ([d4a761c](https://github.com/izzet/oryc/commit/d4a761ced261ccd1c982def81f72bbe5c172b393))
* one header row, grouped menus and resizable side panels ([f3fc696](https://github.com/izzet/oryc/commit/f3fc696512344931e8038970e431ac48bb86e92b))
* **pdf:** keep comments with their quoted words ([4642c5f](https://github.com/izzet/oryc/commit/4642c5f8709bd61886c15143536fbf5cce3ff86f))
* **pdf:** replace the dark page options with an app-wide night mode ([f299bce](https://github.com/izzet/oryc/commit/f299bce81580e3ebbc0fcead5175696c4e5b6fa1))
* run on Linux ([db2e96c](https://github.com/izzet/oryc/commit/db2e96c9b7126773d60a2319904388673e613807))
* run on macOS 12 and later ([ee7eab1](https://github.com/izzet/oryc/commit/ee7eab173720110269723e51466495109cd8f3d6))
* tool toggles in the status bar ([11e9d68](https://github.com/izzet/oryc/commit/11e9d68173e619cb1073ac2b9ece9156ac0446f0))
* wait with --wait on inspect and comment list ([f8d63ac](https://github.com/izzet/oryc/commit/f8d63aca7a7d724d55475236cf24663dafe3b10b))
* **windows:** add a Microsoft Store package ([496cf83](https://github.com/izzet/oryc/commit/496cf831f276803b88bf5037c3c6284f09cdf545))


### Bug Fixes

* **desktop:** dark title bar and round shelf icon on Linux ([1cd3353](https://github.com/izzet/oryc/commit/1cd335362adbb9f8b40c827c56c077140e2204b8))
* **desktop:** depend on the SSH client in the Linux package ([db8e751](https://github.com/izzet/oryc/commit/db8e75188cfd133d8553c9d0a759ca57533628d2))
* **desktop:** give up on a macOS PDF export that never finishes ([c568251](https://github.com/izzet/oryc/commit/c56825164dc33cae849d0420afc247e7e6e27b41))
* **desktop:** keep PDF scrolling within memory on ChromeOS ([2a5a899](https://github.com/izzet/oryc/commit/2a5a8996eb059ad64d1b9a89c2524b3c23de933c))
* **desktop:** recolor pages only where WebKit filters on the CPU ([2697998](https://github.com/izzet/oryc/commit/2697998b8f77083b9659dece5a20f92fd405b2b6))
* **markdown:** highlight comments that name no heading ([a119715](https://github.com/izzet/oryc/commit/a11971529916e9729ff30de0ae489494114f9bda))
* **pdf:** keep citation previews closed while scrolling ([940d6d5](https://github.com/izzet/oryc/commit/940d6d5e7f94194bc696bace3f7ff07ba12c7e35))
* **pdf:** recolor pages once on Linux for night mode ([42dfb69](https://github.com/izzet/oryc/commit/42dfb69c03962901f2d4d106a8506be74150abf2))
* **release:** write checksum files with Unix line endings ([0f0b75a](https://github.com/izzet/oryc/commit/0f0b75a6ac080c4af42f3b670201271686c8ab5a))
* **ssh:** connect directly on Linux when GSSAPI is on ([f4ec0a5](https://github.com/izzet/oryc/commit/f4ec0a5b7b1d8999a30a850519e026a986d9b7e2))

## [0.3.0](https://github.com/izzet/oryc/compare/v0.2.0...v0.3.0) (2026-12-27)


### Features

* **brand:** apply Oryc brand identity, icons, and moss/bone/mint theme ([4b73587](https://github.com/izzet/oryc/commit/4b73587bfc9dba92149dd737c7b64d2db9d03cbe))
* **cli:** add oryc export for headless and open-window Markdown PDF export ([4508e6e](https://github.com/izzet/oryc/commit/4508e6e57ed3c7be7b0cda6fe9d22271b763775e))
* **cli:** rename bridge auth to bridge reconnect ([955c5fc](https://github.com/izzet/oryc/commit/955c5fc52508c8df74adb8e0567780f9b5dbca64))
* **markdown:** add per-document zoom controls and Ctrl+scroll/keyboard shortcuts ([15b17a0](https://github.com/izzet/oryc/commit/15b17a0d0da13112bc2950859fa10dc23acbf7bd))
* **markdown:** add Print and Export PDF support ([76261ba](https://github.com/izzet/oryc/commit/76261ba21798d218752134f660a7aa9a3c84cfca))
* **markdown:** add Select toggle for occurrence highlighting in code blocks ([ce5147b](https://github.com/izzet/oryc/commit/ce5147b624c991bd8a35b6bdee45b9a4191715c0))
* **markdown:** add syntax theme palette, extra languages, and code block language labels ([f49a289](https://github.com/izzet/oryc/commit/f49a2895aae47817808a8110f61f3ea62cfcf317))
* **reader,image:** add Print support for PDF and image documents ([26086c3](https://github.com/izzet/oryc/commit/26086c3cfcacbc8c609573c150f2f29702c6a248))
* **ui:** keep comment sidebar closed on post and add sidebar/export shortcuts ([764fd55](https://github.com/izzet/oryc/commit/764fd55f9965dcc94f039a663d397c0cf07ece39))
* **website:** add Astro site, Pages workflow, and open-source docs ([e0b677d](https://github.com/izzet/oryc/commit/e0b677d61334531b99d31a9f6a6abe48cdc29ee9))
* **website:** configure custom domain oryc.app ([91f8069](https://github.com/izzet/oryc/commit/91f80692cfe3647212bafcb63db295be1e2ba42c))


### Bug Fixes

* **bridge:** remove stale WSL SSH control sockets before authenticating ([0dc6f09](https://github.com/izzet/oryc/commit/0dc6f0945312748e9b32ff312f7e248d23e80087))
* **markdown:** clear code block selection when exiting Select mode ([f81f63a](https://github.com/izzet/oryc/commit/f81f63a208ebca79f1ab1b098428ebbbc329b1c0))
* **markdown:** paint white page margins when exporting PDF in dark mode ([87382ae](https://github.com/izzet/oryc/commit/87382ae1278934cfa316ef6dad13f6a66e571fd3))
* **markdown:** remove hovering Comment button next to headings ([ff23207](https://github.com/izzet/oryc/commit/ff232079f5e5a6e0f8c16c270db1f0c3c2f63a94))
* **markdown:** use standard 0.75in margins for Print and Export PDF ([647e1a1](https://github.com/izzet/oryc/commit/647e1a13069b5171d9c1c9a0b76da40fdc6d8dc7))


### Performance Improvements

* **control:** wake windows on new requests instead of polling ([80112f0](https://github.com/izzet/oryc/commit/80112f0b94696cea99037f69e97d2e324895257a))

## [0.2.0](https://github.com/izzet/oryc/compare/v0.1.0...v0.2.0) (2026-12-14)


### Features

* add durable two-way document comments ([5c69e88](https://github.com/izzet/oryc/commit/5c69e88c12f20f92ac7c2ff57874fffe771a9d12))
* add lightbox zoom and fullscreen viewer for Markdown images and diagrams ([8957204](https://github.com/izzet/oryc/commit/8957204fbd1ef584d5a5ffa83b43e6e47fe74425))
* add Rust core, CLI launcher, and Tauri backend ([04f1ca3](https://github.com/izzet/oryc/commit/04f1ca3380c5be90829d82d54955e8d8c6a6cdb0))
* add WSL bridge transport and persistent auth ([26a9360](https://github.com/izzet/oryc/commit/26a93608175e7b571b859bef89f224699093f199))
* **reader:** add citation previews and grouped reference navigation ([a7cc092](https://github.com/izzet/oryc/commit/a7cc092fac801797ec70954a711790b7ce6d5837))
* **reader:** return to previous position after links ([8f5646a](https://github.com/izzet/oryc/commit/8f5646a74d9f09053191869cd3bb4b9d18250254))
* **reader:** save a copy of remote PDFs ([c6c529f](https://github.com/izzet/oryc/commit/c6c529f6370b1274da7996813f57b15db0465e08))
* **reader:** share accent highlights across internal references ([c1ca04c](https://github.com/izzet/oryc/commit/c1ca04c6949cdb56ff2faad31ea11035182c46f8))
* **reader:** zoom PDF with Ctrl and scroll ([be9841c](https://github.com/izzet/oryc/commit/be9841c05f162b28db356912af826747725931fb))
* show delayed loading indicator for pending Markdown inline images ([6d247aa](https://github.com/izzet/oryc/commit/6d247aaf554df340b7c5d6b2040d34fc62b51395))
* **ui:** add Svelte PDF reader and desktop build tooling ([493ac38](https://github.com/izzet/oryc/commit/493ac38f0f4bd3efbfc79f4a2e8957c09e5590c2))
* **ui:** consolidate PDF update and recovery status in the footer ([f198e7c](https://github.com/izzet/oryc/commit/f198e7cf3afa164174e2da5fa50f9b6cae1c1f80))


### Bug Fixes

* eliminate white background flash on desktop window startup ([cfcb8a0](https://github.com/izzet/oryc/commit/cfcb8a0252299193c0ac43d2e9df72dba0152b83))
* focus authentication input on open ([3947198](https://github.com/izzet/oryc/commit/394719871ac536a977d98dbca1f10f1ef2972c88))
* keep Mermaid diagram lightbox sources valid across opens and reloads ([959f5d9](https://github.com/izzet/oryc/commit/959f5d9d5e2cb28463683957d570a7e7632beab5))
* re-measure image viewport after readout mounts before acknowledging ([097773a](https://github.com/izzet/oryc/commit/097773aea1ab19997ce34671f5d555a4db7d5477))
* **reader:** detect wrapped citation ranges ([c5bad4a](https://github.com/izzet/oryc/commit/c5bad4a01781fb9576c7cd41145670d0791dc1fa))
* remove missing files from recents and Jump List when opened ([4447515](https://github.com/izzet/oryc/commit/4447515b5cd3e4d44c8349b377b06062fa6c8203))
* respect existing WSL SSH ControlPath and improve bridge auth UX ([018c8db](https://github.com/izzet/oryc/commit/018c8dba37e3ee1485487dded403fe1e9b3af0f7))
* **ssh:** honor host key-exchange preferences for NIST ECDH servers ([a8511e1](https://github.com/izzet/oryc/commit/a8511e119b8a1cf24436a798908d744d5ba02307))
* **ssh:** preserve authenticated sessions during PDF rebuilds ([e44b9bd](https://github.com/izzet/oryc/commit/e44b9bd50a187df33dbe8cc371c49d79f41db399))
* surface clear diagnostics when WSL is unavailable ([8f0f9a1](https://github.com/izzet/oryc/commit/8f0f9a1275175ec4f999ac2f2ab22c22f2985eb3))
* **ui:** clarify PDF appearance labels ([19ec955](https://github.com/izzet/oryc/commit/19ec95542fad207d76f604101d0cb35e69359e74))
* use ssh -O forward for WSL bridge tunnels and support Python 3.6 remote client ([e60c574](https://github.com/izzet/oryc/commit/e60c57433c8d8e680421c9f34ccc9bc0af76597a))


### Performance Improvements

* **image,backend:** optimize image viewer, lightbox, snapshot I/O, Jump List, and SSH/WSL caching ([767ebc3](https://github.com/izzet/oryc/commit/767ebc3ef2e242cb87af064b3df1de68e3246d49))
