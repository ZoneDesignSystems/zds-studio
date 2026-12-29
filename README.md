<img src="docs/manual/images/logo.png" alt="" width="96">

# ZDS Studio

ZDS Studio groups small areas, such as census areas or districts, into larger zones. You say
what the zones should achieve, and it searches for the borders. It also shows how much your
results depend on the zones.

**[Website](https://zonedesignsystems.com)** ·
**[Use it online](https://zonedesignsystems.com/app/)** ·
**[Download for Windows](../../releases/latest)** ·
**[Guide](https://zonedesignsystems.com/app/guide/)** ·
**[Manual (PDF)](docs/ZDS_Studio_User_Manual.pdf)**

![ZDS Studio with the small areas of England in zones of equal population](docs/manual/images/design-equal.png)

## What it does

- **Design zones for a goal**: equal totals, similar values, similar rates, moves kept inside,
  or several goals with weights. Every zone is in one piece.
- **Suggest the number of zones**, by comparing your map with shuffled ones.
- **Show how certain the borders are**, and go through every possible zoning of a small map.
- **Measure internal migration** for areas or any zones, see how the indicators change with
  scale, and fit a distance model.
- **Take requests in words.** The assistant finds public UK data, asks before it downloads, and
  makes the zones. It works with online models or with one on your own computer.
- **Work with other programs.** Projects are GeoPackages that GIS programs can open. There is a
  [command line](docs/command-line.md), and a server for AI programs (MCP).

## Get it

| | Windows app | Online version |
|---|---|---|
| Needs | 64-bit Windows 10 or 11 | A recent browser; tried in Edge |
| Size of maps | What your computer can handle | Up to 35,672 areas and 7,264 zones |
| Assistant | With online models or one on your computer | With online models, through OpenRouter |
| Graphics card | Yes | No |
| Your data | Stay on your computer, unless you use an online model | The same |

Windows may warn about the setup file, because it has no paid signature: choose *More info*, then
*Run anyway*. There are no installers for macOS and Linux yet.

Street maps come from [OpenFreeMap](https://openfreemap.org), whose servers see which area is on
screen. You can turn them off.

Two demos come with it: 33,755 small areas of England with Census 2021 counts, and 406 districts of
the United Kingdom with migration flows from 2001 to 2010.

## Build it

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and Tauri's
[system packages](https://tauri.app/start/prerequisites/).

```
cargo test                  # the engine and the command line
cd app
npm install
npm run tauri dev           # the app, while developing
npm run tauri build         # the app and its installers
```

[docs/web-design.md](docs/web-design.md) explains how to build the online version and the website.

## Read more

- [User manual](docs/ZDS_Studio_User_Manual.pdf): installation, every workflow with screenshots, and the methods with equations
- [Command line and project files](docs/command-line.md)
- [Methods](docs/methods.md): how it searches, trial results, and references
- [Architecture](ARCHITECTURE.md): how it is built, and the libraries it uses

## Credits and licence

Made by Konstantinos Daras. The distance model follows ASPIC, the spatial interaction program by
Prof John Stillwell, and the migration indicators follow the IMAGE Studio.

Copyright 2026 Konstantinos Daras. The program is under the [Apache License 2.0](LICENSE).
The demo data are not covered by that. They come from the Office for National Statistics, under the
[Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).
Contains National Statistics data and OS data © Crown copyright and database right 2026. The website's
font, Overpass, is under the [SIL Open Font License](site/overpass-LICENSE.txt).
