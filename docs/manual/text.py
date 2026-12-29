"""The words of the user manual. build.py makes the Word file and the PDF from them, and web.py the web page."""
from equations import bar, frac, inside, root, size, sub, sup, t, total

ACKNOWLEDGEMENTS = (
    "The distance model of ZDS Studio follows ASPIC, the spatial interaction program made by Prof John Stillwell. The migration indicators, and the comparison of many zonings, follow the IMAGE Studio (Stillwell, Daras and Bell 2018).",
    "The demos use data of the Office for National Statistics and Ordnance Survey. Their licence is in Appendix E.")

ABBREVIATIONS = [("AIC", "Akaike information criterion"), ("AI", "Artificial intelligence"), ("ASPIC", "The spatial interaction program by Prof John Stillwell"), ("BIC", "Bayesian information criterion"), ("CMI", "Crude migration intensity"),
         ("CRS", "Coordinate reference system"), ("CSV", "Comma-separated values, a plain table"), ("GIS", "Geographical information system"), ("LSOA", "Lower layer Super Output Area, a small census area of England and Wales"),
         ("MAUP", "Modifiable areal unit problem"), ("MCP", "Model Context Protocol, by which AI programs use other programs"), ("MEI", "Migration effectiveness index"), ("MSOA", "Middle layer Super Output Area, a group of LSOAs"), ("ONS", "Office for National Statistics"), ("SHP", "Shapefile")]


def write(d, VERSION):
    # 1 ---------------------------------------------------------------------------
    d.h1("Introduction")
    d.h2("What ZDS Studio does")
    d.p("ZDS Studio groups small areas, such as census areas or districts, into larger zones. Each zone is in one piece. You say what the zones should achieve, and the app searches for the zones that do it best:",)
    d.bullets("**equal totals**, for example the same population in each zone;", "**similar values** inside each zone, such as a similar share of people with a disability;", "**similar rates** of cases in a population, allowing for chance;",
              "**moves kept inside**, so that most people who move stay in the zone;", "or **several of these together**, each with a weight.")
    d.p("It also shows how much results depend on the zones: it can go through every possible zoning of a small map, show how certain each border is, and work out internal migration indicators and a distance model for areas or zones at any scale.",
        "The migration part follows the IMAGE Studio (Daras 2014) and the program ASPIC by Prof John Stillwell. Every method is explained in a section called *Method* next to the steps that use it, with sources in Appendix E.")
    d.h3("Words used in this manual")
    d.table("words", "Words used in the app and in this manual", (3.2, 12.3), ("Word", "Meaning"), [
        ("Area", "One shape of your map. Areas are never cut."), ("Zone", "A group of linked areas."), ("Zoning", "One way to divide the whole map into zones."),
        ("Criterion or goal", "Something that zones should achieve, such as equal totals."), ("Start", "One search from a random beginning. Each gives one zoning."),
        ("Run", "One press of *Design zones*. It keeps the zonings of all its starts, best first."), ("Scenario", "A name for a set of settings, so that runs can be told apart."),
        ("Study", "A look at every possible zoning of a small map."), ("Flow", "The number of people who moved from one area to another, in that direction."), ("Project", "One `.gpkg` file with the map, data, settings and all results.")])

    d.h2("Installation", "install")
    d.h3("What you need")
    d.table("needs", "What the computer needs", (4, 11.5), ("Item", "Needed"), [
        ("Windows", "64-bit Windows 10 or 11. The app has been tested on Windows 11."), ("Disk space", "About 115 MB, demo data included. A project of the England demo takes about 100 MB more."),
        ("WebView2", "The Microsoft component that draws the window. Windows 11 has it. If it is missing, setup downloads it, which needs the internet once."),
        ("Rights", "None for the `.exe` setup, which installs for you only. The `.msi` package installs for all users and needs an administrator."),
        ("Graphics card", "Optional. It can speed up some large designs; see {gpu}."), ("Internet", "Only for street maps and for the assistant ({assistant-section}). Everything else works offline. An AI program that you connect may use the internet itself; see {agents}.")])
    d.p("There are no other programs to install. Python, a GIS or a database are not needed. Installers for macOS and Linux are not made yet; there the app can be built from its source code (see {source}).")
    d.h3("Installing")
    d.p(f"You need one of these two files:")
    d.bullets(f"`ZDS Studio_{VERSION}_x64-setup.exe`: for one user. **Choose this one if in doubt.**", f"`ZDS Studio_{VERSION}_x64_en-US.msi`: for all users of a computer, or for an IT department that installs programs centrally.")
    d.steps("Close ZDS Studio if it is open, and double-click the setup file.",
            "Windows may say that it protected your PC, because the file has no paid signature. If you got the file from a source you trust, choose *More info* and then *Run anyway*.",
            "On the welcome page ({setup}, left), choose **Next**.", "Keep the suggested folder or choose another with **Browse** ({setup}, right). **Next** installs the app straight away.",
            "On the last page, choose whether to start the app and to put a shortcut on the desktop, then choose **Finish**.")
    d.figure("setup", "The setup wizard: welcome page, and choice of folder", 7.6, "setup-1", "setup-2")
    d.p("The app is now in the Start menu as **ZDS Studio**. To check the installation, open it and try one of the demos ({quick}).")
    d.h3("Updating and removing")
    d.p("To update, run the setup file of the newer version. Your projects are separate files and are not touched. A newer version opens older projects. An older version may not open projects that a newer one has saved, so keep a copy if you need both.",
        "To remove the app, open *Settings*, *Apps*, *Installed apps* in Windows, find **ZDS Studio** and choose *Uninstall*. The uninstaller can also delete the app's own settings, which are only the theme, the street map choice and the list of recent projects. Your project files stay where you saved them.")
    d.h3("Building from the source code", "source")
    d.p("This is only for programmers, and for macOS and Linux. You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the [system packages of Tauri](https://tauri.app/start/prerequisites/). In the folder of the source code:")
    d.code("cd app\nnpm install\nnpm run tauri build        makes the app and its installers\ncd ..\ncargo build --release      makes the command-line program zds")
    d.p("The installers appear in `target/release/bundle` and the command-line program in `target/release`. The setup files do not include the command-line program (Appendix C), but the app itself can work with AI programs ({agents}).")

    d.h2("First steps", "quick")
    d.p("The first screen ({welcome}) makes a new project, opens an existing one, or makes a project from one of two demos. **Ask the assistant…** makes one from public data ({assistant-section}). Once you have projects, it lists the recent ones too. **Help** opens this manual as a PDF, without the internet.")
    d.figure("welcome", "The first screen", 9.5)
    d.table("demos", "The two demos", (3, 6.6, 5.9), ("Demo", "Map", "Data"), [
        ("Zones demo", "33,755 small areas (LSOAs) of England", "Census 2021 counts: population, age, sex, health, disability and economic activity"),
        ("Migration demo", "406 districts of the United Kingdom", "Population and moves between districts for each year from 2001 to 2010")])
    d.p("To make your first zones:")
    d.steps("Choose **Zones demo…** and say where to save the project.", "Under *Goals*, keep *Equal totals* and choose the field `POP_TOTAL`.", "Under *Neighbours*, tick **Link islands to their nearest neighbour**.",
            "Under *Zones*, enter 300 as the number of zones.", "Choose **Design zones**. After a few seconds the map shows 300 zones with nearly the same population ({window}).")

    d.h2("The window")
    d.figure("window", "The parts of the window", 16)
    d.table("parts", "The numbered parts of the window", (1.4, 14.1), ("Part", "What it is for"), [
        ("1", "**Top bar.** Name of the project, street map, light or dark theme, new and open project, *Export project*, and *Help*, which opens this manual."),
        ("2", "**Settings.** Two tabs, *Design* and *Assistant* ({assistant-section}). *Design* has, from top to bottom: data, goals, neighbours, zones and, for maps of up to 64 areas, every possible zoning."),
        ("3", "**Design button.** Starts the search. During a search it shows the progress and a *Cancel* button. A cancelled run saves nothing. If a setting is missing, the reason is written here."),
        ("4", "**Map.** Turn the wheel to zoom and drag to move. Rest the pointer on an area to see its code and zone. Click a zone to select it, here and in the table."),
        ("5", "**Results.** With several kinds of results, buttons at the top switch between *Runs*, *All zonings* (studies) and *Migration*.")])
    d.h3("Street map and theme")
    d.p("**Street map** shows streets behind the zones ({streets}). They come from [OpenFreeMap](https://openfreemap.org) over the internet, so its servers can see which part of the world is on your screen. They never get your data. With the street map off, the app uses the internet only when you use the assistant. It needs a map with a known coordinate system.",
        "**Dark theme** and **Light theme** change the colours of the window. Both choices are remembered.")
    d.figure("streets", "Zones over the street map", 11.5)

    d.h2("Using it in a browser", "browser")
    d.p("The online version at [zonedesignsystems.com/app](https://zonedesignsystems.com/app/) needs no installation. It is the same app, and your data stay on your computer, except for what the assistant sends ({model-choice}). {browser-differences} lists what differs.")
    d.table("browser-differences", "How the online version differs from the Windows app", (4, 11.5), ("Subject", "In the browser"), [
        ("Size", "Maps of up to 35,672 areas, the number of LSOAs in England and Wales, and designs of up to 7,264 zones, the number of MSOAs. For more, use the Windows app."),
        ("Speed", "It uses up to 8 processor cores if the browser allows it, otherwise one, and no graphics card, so large maps can take longer. Finding the number of zones for all of England takes minutes."),
        ("Projects", "The browser keeps a project after each change, and lists it on the first screen under *Your projects*. It is kept only in that browser on that computer, where anyone who uses it can open or remove it. Clearing the browser's data removes it too, so choose **Export project…** for a copy that is safe or that you can open in the Windows app. A demo is kept once you change it."),
        ("Files", "What you save arrives in your downloads. For a shapefile, choose all its parts together, or a `.zip` that holds them."),
        ("Assistant", "It works through your own account at OpenRouter only. The key is forgotten when you close or reload the page, unless you tick **Keep the key in this browser**. Do not do that on a shared computer. A conversation is lost when you close the page, but its projects are kept. The assistant cannot read your files, so add them yourself with the buttons of the app. The file of moves between districts is marked *Pre-downloaded*: the ONS website does not let web pages read it, so ours holds a copy.")])

    # 2 ---------------------------------------------------------------------------
    d.h1("Projects and data")
    d.p("A project is one file ending in `.gpkg`. Your map and tables are copied into it, and the original files are never changed. Every result is saved in it at once, so there is no *Save* button.")
    d.note("**A project contains your source data.** Take care when you share it if the data are confidential. {copies} shows how to share a project without them.")
    d.h2("Preparing your data")
    d.table("inputs", "Files that ZDS Studio reads", (3, 3.8, 8.7), ("Data", "Format", "Needs"), [
        ("Map", "Shapefile (`.shp` with its `.dbf`, `.shx` and `.prj`) , GeoJSON or GeoParquet", "One polygon or multipolygon for each area. A field with a different code for every area is strongly advised."),
        ("Tables", "CSV or Excel (`.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods`)", "A header row and a column with the same area codes as the map. Notes above the header row of an Excel sheet are skipped. Save CSV files as UTF-8; Excel calls this *CSV UTF-8*."),
        ("Flows", "CSV or Excel", "A list with origin, destination and number of movers, or a square table. Rows are taken as origins; you can swap the directions."),
        ("Links", "CSV", "Two columns with the codes of neighbouring areas.")])
    d.bullets("Repair broken polygons first, in a GIS such as QGIS (*Check validity*, *Fix geometries*).", "If one area is stored as many rows, dissolve them by the area code first.",
              "Keep counts as counts. The app divides by a population where needed, and only counts can be added up for zones.", "A field with missing values is marked and cannot be used as a goal.",
              "Use a projected coordinate system, such as British National Grid, if you can. Distances in longitude and latitude are worked out over the globe.")
    d.h2("Making a project")
    d.steps("Choose **New project…**, then **Choose map…** and pick the map file ({new-project}).", "Choose the **area code**. Only fields with a different value for every area are listed. Without one, areas are numbered from 1.",
            "Tick the fields to copy into the project. You can add more later.", "If the file does not state its coordinate system, enter it, for example `EPSG:27700`. Only the street map and distances in km need it.", "Choose **Create project…** and say where to save it.")
    d.figure("new-project", "Making a project from a map file", 10.5)
    d.p("If the names in a shapefile are unreadable, the app asks for its text encoding, for example `windows-1253` for Greek.")
    d.h2("Adding fields and tables")
    d.p("Under *Data*, **Add fields from map…** adds more fields of a map file, and **Add table…** adds columns of a CSV or Excel table ({add-table}). If a workbook has several sheets, choose one first. Choose the field with the area codes, tick the columns to add and choose **Add fields**. Rows are matched by code, so their order does not matter. Fields already in the project are never overwritten, so earlier results stay valid.")
    d.figure("add-table", "Adding columns from a sheet of an Excel workbook", 9.5)
    d.h3("Removing fields", "remove-section")
    d.p("**Remove fields…** under *Data* takes fields out of the project that are wrong or no longer needed ({remove-fields}). Tick them and confirm. A field that a run, a study or the rates of flows need cannot be ticked, and the list says what needs it. Removing cannot be undone, but the files that the fields came from are not touched, so they can be added again.")
    d.figure("remove-fields", "Removing a field that nothing needs", 8.5)
    d.h2("Neighbours", "neighbours-section")
    d.p("A zone can only join areas that are linked. Links are found from the map ({neighbours}), and you can change them.")
    d.figure("neighbours", "Settings for neighbours", 7.5)
    d.bullets("**Link areas that share** *a stretch of border* is the usual choice. *A border or a corner* also links areas that touch in one point.",
              "**Link islands to their nearest neighbour** appears when the map is in several pieces. Without it, no zone can span two pieces, and you need at least as many zones as pieces.")
    d.h3("Editing links on the map")
    d.steps("Choose **Edit links on the map**. All links are drawn as lines ({links}).", "To add a link, click one area and then the other, for example where a bridge or ferry joins them.",
            "To remove a link, choose **Delete a link** and click its line, for example across a river without a bridge.", "Each change is listed and can be taken back one by one, or with **Undo last change**.", "Choose **Finish editing**.")
    d.figure("links", "Editing links on the map: the red line is a link added by hand", 14.5)
    d.p("Links are kept in the project, and each run records those it used. **Save links…** writes all pairs of neighbours to a CSV table. **Load links…** reads such a table, also the contiguity files of the IMAGE Studio, for another project of the same map. Pairs that are not in the file are unlinked.")
    d.h3("Method: finding neighbours")
    d.p("Borders are matched first by identical line segments. Segments left over are matched where they lie on top of each other, so that neighbours drawn with different corner points are still found. Positions count as equal within one ten-millionth of the size of the map. The length of each shared border is kept, for the goal of compact shapes. *Stretch of border* and *border or corner* are known as rook and queen contiguity.",
        "For islands, the smallest separate piece is linked to its nearest area elsewhere, again and again, until the map is one piece. Your added links are applied before this, and your deletions last.")

    # 3 ---------------------------------------------------------------------------
    d.h1("Designing zones")
    d.h2("Choosing a goal", "goals")
    d.p("Under *Goals*, choose what **zones should have** ({goal-equal}). Give the scenario a name to find its runs again later.")
    d.figure("goal-equal", "The goal of equal totals", 7.5)
    d.table("goal-table", "The four goals", (3.2, 5.2, 7.1), ("Goal", "Use it for", "Settings"), [
        ("Equal totals", "Zones with the same population, workload or budget", "**Field**: a count. **Count large gaps for more**: squares the gaps, which avoids single zones that are far off."),
        ("Similar values inside", "Zones of areas that are alike", "**Field**, and **Divide by** to make a share or rate. **Use logarithms** for fields with a few very large values."),
        ("Similar rates inside", "Cases of an illness, crime or another event in a population", "**Cases** and **Population**. **Judge by chi-square** in place of deviance."),
        ("Moves kept inside", "Zones like travel-to-work or migration regions", "**Flows**. **Count only what exceeds chance**. See {moves-section}.")])
    d.note("**Counts and shares.** For similar values, divide a count by its population. Otherwise areas are matched by how many people they have, and not by what they are like. Use *similar rates* and not *similar values* when cases are few: a small area can have a very high or low rate by chance alone.")
    d.h3("Method: equal totals", "m-equal")
    d.p("With total *T* of the field on the whole map and *K* zones, every zone should have *T/K*. The score adds up the gaps of all zones, squared if large gaps count for more, and as they are if not. Lower is better:")
    d.equation(sub("S", "squared"), " = ", total("z", sup(inside((sub("T", "z") + t(" − ") + frac("T", "K"))), "2")), t("          "), sub("S", "absolute"), " = ", total("z", size(sub("T", "z") + t(" − ") + frac("T", "K"))))
    d.p("The results show the average gap and the largest gap in percent, which are easier to read than the score.")
    d.h3("Method: similar values", "m-similar")
    d.p("The value of each area (divided by the other field and with its logarithm taken, if wanted) is first standardised: its mean is taken off and it is divided by its standard deviation. The score is the within-zone sum of squares, which measures how far areas are from the mean of their own zone:")
    d.equation("S = ", total("z", total("i in z", sup(inside(sub("x", "i") + t(" − ") + sub(bar("x"), "z")), "2"))))
    d.p("With all areas in one zone the score equals the number of areas. The results say what share of the differences lies *between* zones and not inside them: 100% would mean that all areas in a zone are the same. Every area counts the same, whatever its population.")
    d.h3("Method: similar rates", "m-rates")
    d.p("Cases are counts, so they vary by chance, and more so relative to their size when they are few. The score compares the cases *O* of each area with those expected if its zone had one common rate, *E* = population of the area × cases of the zone ÷ population of the zone. The standard choice is the Poisson deviance *D*. Pearson's chi-square *X*² is the alternative:")
    d.equation("D = 2", total("i", sub("O", "i") + t(" ln", True) + frac(sub("O", "i"), sub("E", "i"))), t("          "), sup("X", "2"), " = ", total("i", frac(sup(inside(sub("O", "i") + t(" − ") + sub("E", "i")), "2"), sub("E", "i"))))
    d.p("Within a zone the cases minus the expected cases add up to 0, so the usual last term of the deviance drops out. Using statistical fit to design zones for health data follows Daras (2005).")

    d.h2("Several goals together", "several")
    d.p("Choose **Add criterion** to add a goal, and set the weights with the sliders ({goals-mixed}). The weights always add up to 100%: raising one lowers the others. **Equal weights** sets them all the same.")
    d.figure("goals-mixed", "Two goals with equal weights, and what each achieved", (6.0, 7.6), "goals-mixed", "results-mixed")
    d.p("After a design, the results show for each goal how much better it is than in random zones, and how much of the gain it could have had alone it still got. If one goal gets too little, raise its weight and design again.",
        "Mixing is a compromise: each goal usually does worse than alone. The app warns when two criteria are closely related, because what they share then counts nearly twice, and when a field has a few very large values.")
    d.h3("Method: putting goals on one scale", "m-mixed")
    d.p("Goals are measured in different units, so they cannot simply be added up. For each goal *g* the app finds two figures: the average score *R* of 10 random zonings, and the best score *B* of a short search of 16 starts for that goal alone. The combined score weighs each goal by its weight *w* and by how much it can gain:")
    d.equation("S = ", total("g", sub("v", "g") + t(" ") + frac(sub("S", "g"), sub("R", "g"))), t("     with     "), sub("v", "g"), " ∝ ", frac(sub("w", "g"), t("1 − ") + frac(sub("B", "g"), sub("R", "g"))))
    d.p("The weights *v* add up to 1. Random zonings score 1, and lower is better. Without the second figure, equal totals would rule nearly every mixture: they can fall to almost 0, while the best zones for keeping moves inside score only about 14% below random. A gain of less than 2% is taken as 2%, so that a goal which zones hardly affect cannot rule the others.",
        "The *part of the gain* shown in the results is (1 − *S*/*R*) ÷ (1 − *B*/*R*). For equal totals with squared gaps, the square root of these ratios is used, so that the figures speak of the gaps themselves. Bringing goals to a similar size before adding them up is usual (Marler and Arora 2005); measuring from random zonings to the best of each goal alone is this app's own choice. Runs made before version 0.11.0 used only the first figure, so their combined scores cannot be compared with new ones.",
        "Two criteria count as closely related when their correlation is 0.8 or more, in either direction.")

    d.h2("Settings for the zones", "settings")
    d.figure("zones-settings", "Settings for the zones, with *More settings* open", 5.4)
    d.table("settings-table", "Settings for the zones", (4.3, 2.4, 8.8), ("Setting", "At first", "What it does"), [
        ("Number of zones", "", "Set it yourself, or choose *Find it for me*: see {number}."),
        ("Fewest areas in a zone", "3", "Keeps out tiny zones made of one or two unusual areas. 1 sets no limit."),
        ("Compact shapes", "0.10", "0 ignores shape. 1 weighs short borders as much as all the goals together. Raise it if zones are ragged."),
        ("Use graphics card", "off", "See {gpu}. Shown only if a card is found."),
        ("Random starts", "200, or 20", "How many searches to make: 20 on maps over 2,000 areas. More starts can find better zones and take longer."),
        ("Shuffled maps", "19, or 5", "Only for finding the number of zones."),
        ("Seed", "1", "The number that random choices begin from. The same version, data, settings and seed give the same zones."),
        ("Improve the best starts", "on", "Simulated annealing: slower, but zones usually fit better."),
        ("Solve small groups of zones exactly", "on", "Helps when zones have about 12 areas or fewer.")])

    d.h2("Running a design")
    d.steps("Set the goals, neighbours and zones.", "Choose **Design zones**. Settings cannot be changed while it runs, and **Cancel** stops it without saving.", "The best zoning appears on the map, and all zonings found are kept in the project.")
    d.figure("design-equal", "300 zones of England with nearly equal populations", 14.5)
    d.h3("Method: the search", "m-search")
    d.p("There are far too many zonings to try them all, except on very small maps ({study-section}). The app searches in the spirit of Openshaw's automated zoning procedure (Openshaw 1977). Each start goes through these steps:")
    d.steps("**Beginning.** Every other start grows the wanted number of zones from random areas. The others grow many small zones and then merge the two neighbours that cost least, again and again, until the number is right. Merging finds strong patterns that moving single areas misses.",
            "**Mending.** Zones with fewer areas than allowed join the neighbour that costs least, and other zones are split where that helps most.",
            "**Moving.** Areas on a border move to the zone next door whenever that lowers the score and leaves both zones in one piece and large enough, until no move helps.",
            "**Annealing.** The best fifth of the starts, 32 at most, are improved by simulated annealing (Kirkpatrick and others 1983). Moves that make things worse are now also accepted, by chance, and less often as it cools. This leads out of dead ends.",
            "**Exact groups.** In the same starts, two or more neighbouring zones with up to 24 areas together are redrawn in the best possible way by going through all ways to divide them.",
            "**Ranking.** All zonings are put in order of their score and saved.")
    d.p("During annealing, a move that raises the score by *Δ* is accepted with probability")
    d.equation("P = exp", inside(t("−") + frac("Δ", "τ")))
    d.p("The temperature *τ* starts at 0.3 times the median size of a change and falls evenly by ratio to a hundredth of that, in 200 to 1,000 passes over the map. These figures were found by trial on maps of 395 to 33,755 areas.",
        "**Compact shapes.** With compactness *c*, border length *L* between zones and average border length *L*₀ of the 10 random zonings, the search lowers the score, divided by its random average, plus *c* × *L*/*L*₀. The scores shown leave compactness out.",
        "The result is a very good zoning, but there is no proof that nothing better exists. {agree} helps to judge that.")

    d.h2("Reading the results", "results")
    d.p("The panel on the right shows the run, the zoning and what each goal achieved. Choose another run or zoning from the lists. The table has a row for each zone: click a heading to sort, and a row to find the zone on the map.")
    d.bullets("**Score**: lower is better. Compare scores only between designs with the same goals, data and number of zones.", "**Better than random**: how far the score is below the average of 10 random zonings.",
              "**Border between zones**: the total length, in the units of the map. Shorter means more compact zones.", "**Use these settings** loads the settings of the run shown, to repeat or change it.")
    d.h3("How many starts agree", "agree")
    d.p("The app says how many different zonings the starts found, and how many starts found the best one. If several starts agree, it is more likely that nothing better exists. In 160 trials on pieces of the England demo with 25 to 40 areas and 20 starts, the best zoning was also the best of 3,000 starts in 32 of 50 cases when one start had found it, and in 31 of 32 when four or more had. On maps of 100 areas or more, all starts usually give different zonings, and more starts nearly always find something a little better.")
    d.p("*Method.* Each zoning gets a code that depends only on which areas are together, and not on the zone numbers. Equal codes mean the same zones.")

    d.h2("Finding the number of zones", "number")
    d.steps("Under *Zones*, choose **Find it for me**. You can set the range to try, and whether to judge by BIC (stricter) or AIC (allows more zones).", "Choose **Find number of zones**. This takes longer than one design.",
            "The curve shows the suggestion, and a band of numbers that fit about as well ({curve}). Click the curve to choose another number.", "Choose **Design zones**.")
    d.figure("curve", "The number of zones for similar shares of people with a disability in England: 194 is suggested, and 134 to 296 fit about as well", 6.6, crop=0.385)
    d.bullets("For **one goal** of similar values, or of similar rates by deviance, the app suggests a number.", "For **moves kept inside** beyond chance, it draws the curve and selects the lowest point, where zones keep the most moves beyond chance. There is no statistical test for this goal, so no range is given.",
              "For **equal totals alone**, enter the total wanted in each zone, and the app works out the number.", "For **several goals** and for chi-square there is no statistical best number. The app draws the scores, and you choose, for example where the curve stops falling quickly.")
    d.h3("Method: BIC and AIC corrected for luck", "m-bic")
    d.p("More zones always fit better, so each extra zone must earn its place. The usual BIC charges for each zone, but not for having picked the best of very many zonings, so a good search finds \"zones\" in pure noise. Here the same search is also made on maps whose values are shuffled between areas. The fit found there is luck, and is taken off. With *n* areas, *K* zones and the score *S* of similar values or rates:")
    d.equation("BIC = n ", inside(t("ln ", True) + t("S − ") + bar(t("ln ", True) + sub("S", "shuffled"))), " + (K − 1) ", t("ln ", True), "n")
    d.equation("AIC = n ", inside(t("ln ", True) + t("S − ") + bar(t("ln ", True) + sub("S", "shuffled"))), " + 2 (K − 1)")
    d.p("The bar is the mean over the shuffled maps. About 20 numbers across the range are tried, and up to 8 more near the best. A smooth curve is drawn through them (a parabola fitted around each place, near points counting most), and its lowest place is the suggestion. The band holds the numbers where the curve is higher by no more than twice the usual distance of the points from it. Annealing, exact groups and the graphics card are not used here, because they distorted the suggestion in trials.",
        "The app also says how many shuffled maps look as patterned as yours. If some do, the zones may be down to chance. In trials with 12 planted zones on a map of 395 areas, the suggestion was 12 to 14 for a strong pattern and 5 to 12 for a weak one, so treat it as a good region and not an exact answer.")
    d.note("The correction with shuffled maps is new in ZDS Studio. It has not been published or peer reviewed.")

    d.h2("How certain borders are", "borders-section")
    d.p("Many zonings are often almost as good as the best. Tick **Show how certain borders are** to see which borders they share ({borders}). The thicker a line, the more of the good zonings have a border there. The slider sets what counts as good: from 1% to 20% worse than the best, 5% at first.")
    d.figure("borders", "Borders by how many good zonings have them. This study went through every zoning, so the shares are exact", 13.5)
    d.bullets("Rest the pointer on a border to see its share.", "For a run the shares are estimates, and the app says how far they may be off. **Look for longer** takes four times as long and is more reliable.", "**Save borders…** writes them as a table or as lines for a map.")
    d.p("A certain border depends on your goals, the number of zones and the data being right. It says nothing about errors in the data.")
    d.h3("Method: counting good zonings", "m-borders")
    d.p("A zoning is good if its score, with compactness, is at most the chosen percentage above the best. A study of every zoning ({study-section}) counts them all, so the shares are exact.",
        "For a run, 32 random walks go from zoning to zoning, moving one area at a time. All good zonings that a walk can reach are visited equally often in the long run. Worse ones are passed through but not counted, and less often the worse they are. This is a Metropolis sampler. The doubt shown is the typical gap between the shares from one half of the walks and from the other. The true error can be larger: on large maps, short walks make borders look more certain than they are. On maps of 20 to 30 areas with known answers, the average error was below 1 percentage point in 33 of 36 trials, and 3.7 at worst.")

    d.h2("Using a graphics card", "gpu")
    d.p("If the computer has a suitable graphics card, **Use graphics card** appears under *Zones*. It works for a single goal of similar values, or of similar rates without chi-square, and helps most on large maps with many starts. Zones differ slightly from those of the processor and may differ between cards. Each run records the card used.")
    d.p("*Method.* A processor changes one area at a time. The card moves many areas that do not touch in the same step, and merges many small zones in the same round. The processor then makes the last merges, mends zones that are too small, continues the best eighth of the results, and does the annealing, the exact groups and the final scores.")

    # 4 ---------------------------------------------------------------------------
    d.h1("Every possible zoning of a small map")
    d.p("The results of an analysis change with the zones used, even if the data stay the same. This is the modifiable areal unit problem (MAUP), shown by Openshaw and Taylor (1979). It has two parts: the *scale effect* of the number of zones, and the *zoning effect* of where the borders run. For maps of up to 64 areas, ZDS Studio can go through every zoning and show both.")
    d.h2("Making a study", "study-section")
    d.steps("Open a project with 64 areas or fewer, and set the goals, neighbours and number of zones as for a design.", "Go to **Every possible zoning** at the end of the settings ({study-settings}). It is shown only for small maps.",
            "Choose two values to **compare**, such as the share of people with a disability and the share in work, and a field to **check zone sizes by**.", "To see the scale effect too, enter a second number under **Also every number of zones up to**.",
            "Choose **Count them** to see how many zonings there are, and then **Study them**.")
    d.figure("study-settings", "Settings for a study of 25 areas in 4 to 7 zones", 6.4)
    d.h2("Reading a study")
    d.p("The chart shows how a statistic spreads over all zonings ({study}). The solid line is the zoning on the map, and the dashed line is the value for the areas themselves. In this example the correlation between two values is −0.61 over the 25 areas, but anything from −0.94 to 0.47 in the middle 90% of zonings with 4 zones.")
    d.figure("study", "A study: spread of the correlation over 7.5 million zonings, and by number of zones", 13.5)
    d.bullets("**Statistic** chooses what the charts show. Appendix B explains each.", "**By number of zones** shows the median, the middle half and the middle 90% for each number. Click a number to show it.",
              "**Show on the map** shows the best zoning, or the one with the lowest or highest value of the statistic.", "**Save statistics…** writes the statistics of all zonings kept to a CSV file for R, Python or Excel. For work on what is typical, use the rows marked `random`, because the best zonings are not typical.")
    d.p("The project keeps every zoning when there are up to 100,000. Of more, it keeps the best 1,000, a random 1,000 and the extremes of each statistic. The spread is always over all zonings visited.")
    d.h2("Method: counting, visiting and drawing")
    d.p("**Counting.** The number of zonings is counted without listing them, by going over the map area by area and remembering only how the zones meet at the edge of the part already done. Counting connected divisions of a graph is hard in general (Simon and others 2011), so some maps, mostly of 50 areas or more, are too wide to count.",
        "**Up to a billion zonings** are all visited. The best is then proven. **Of more**, 100,000 are drawn at random from the count, each with exactly the same chance, and the app tries for about a minute to prove the best zoning by dropping every branch that cannot beat it. It always says whether the best is proven.",
        "**Statistics.** The value of a zone is the total of the field divided by the total of the other field, or the mean of its areas if nothing is divided. Zones count equally in correlations and regressions, and also by population in the weighted versions, a question raised by Robinson (1956). The formulas are in Appendix B.")

    # 5 ---------------------------------------------------------------------------
    d.h1("Internal migration")
    d.p("With flows of people between areas, ZDS Studio works out migration indicators for areas and zones, fits a model of movement and distance, and shows how all of this depends on the zones. Commuting or other flows can be used in the same way.")
    d.h2("Adding flows", "flows-section")
    d.steps("Under *Data*, choose **Add migration flows…** and pick the CSV or Excel file ({add-flows}). If a workbook has several sheets, choose one.", "Check the columns for **From**, **To** and **Movers**. They are recognised by their contents. If the file uses other codes than the area codes, choose the field that holds them.",
            "Read the examples, such as \"4,609 moved from 00FA to 00FB\". If they are the wrong way round, choose **Swap directions**. For a square table the app shows what the corner of the table says. The yearly tables of the ONS between districts, for example, have origins as columns, so they must be swapped.", "Decide about anything in a yellow box ({flow-problems}). Nothing is added until you do.",
            "Give the flows a name, such as the year, and choose the **population** for rates.", "Choose **Add flows**. A project can hold several sets.")
    d.figure("add-flows", "Adding flows: the file is described before anything is added", 9.5)
    d.table("flow-problems", "Things to decide about before flows are added", (5.2, 10.3), ("The app finds", "Your choice"), [
        ("Codes that are not on the map", "**Leave them out**, for example moves from abroad. First check that they are not a sign of the wrong code field, or of totals in the file."),
        ("Repeated pairs", "**Add them up**, for example when a file has a row for each age group."), ("Flows below 0", "**Take them as 0**. Some estimates have such values.")])
    d.bullets("A flow has a direction. A pair of areas has two flows, one each way, and need not be neighbours.", "A pair that is not in the file has no movers.",
              "Moves inside areas are used if the file has them. Many files do not; indicators that need them then say *no data*, never 0.", "The best population for rates is that at the middle of the period of the moves.")
    d.p("A list looks like this. The column names are free:")
    d.code("origin,destination,movers\nE06000001,E06000002,120\nE06000002,E06000001,80\nE06000001,E06000001,300")

    d.h2("Indicators and maps", "indicators-section")
    d.p("The **Migration** tab ({migration}) shows the indicators of the whole map, and colours the areas by any local indicator. Arrows show the largest flows.")
    d.figure("migration", "Net migration of UK districts in 2010, with the 50 largest flows", 14)
    d.bullets("**Flows** and **Population, for rates** choose the data.", "**Colour areas by** chooses the indicator. For values above and below 0, blue is a gain and red a loss.",
              "Click an area for its own flows, inward in blue and outward in brown, and all its indicators ({migration-area}).", "**Fewest movers that connect two areas** sets what counts as a connection for the index of connectivity.",
              "**Save** at the end of the panel writes the indicators, the flows drawn, or all flows, as tables or map layers. **Remove these flows** takes the set out of the project, unless a run or study used it as a goal.")
    d.figure("migration-area", "The flows and indicators of one district", 11.5)
    d.figure("migration-whole", "Indicators of the whole map", 5.2)
    d.h3("Indicators of zones")
    d.p("After a design, choose **Between zones of run …** to work out everything for the zones ({migration-zones}). Moves between areas of the same zone are then moves inside it.")
    d.figure("migration-zones", "Migration between eight zones", 13.5)
    d.h3("Method: the main indicators", "m-indicators")
    d.p("The definitions follow Bell and others (2002), Rees and others (2017) and Stillwell, Daras and Bell (2018). *M* is the number of movers between areas or zones, *P* the population, *D* the inflow and *O* the outflow of each area *i*. The crude migration intensity, the effectiveness index and the aggregate net migration rate are")
    d.equation("CMI = 100 ", frac("M", "P"), t("        "), "MEI = 100 ", frac(total("i", size(sub("D", "i") + t(" − ") + sub("O", "i"))), "2M"), t("        "), "ANMR = 100 ", frac(total("i", size(sub("D", "i") + t(" − ") + sub("O", "i"))), "2P"), " = ", frac("CMI × MEI", "100"))
    d.p("Intensity says how many people move. Effectiveness says how far moves change where people live: near 0, inflows and outflows balance. The net rate combines both. Appendix A lists all 23 indicators of the whole map and 31 of each area or zone.",
        "**Distances** are straight lines between the centres of gravity of areas, or run over the globe for maps in longitude and latitude. A move inside an area counts as √(area ÷ π), the radius of a circle of the same size, as in ASPIC. In zones, everyone still moved the distance between their own two areas. Means and medians count people, not pairs of areas.")
    d.note("**Values can differ from the IMAGE Studio.** The older program computed some indicators differently from their published definitions, among them mean distance, the net migration rate, and the inequality and Theil indices. ZDS Studio uses the published ones. The short names, such as `G_CMI`, are the same.")

    d.h2("Distance model", "model-section")
    d.p("The model describes how movement falls with distance, given how many people leave and reach each place.")
    d.steps("In the *Migration* tab, go to **Distance model** ({distance-model}).", "Choose whether movement falls **with a power of distance** or **exponentially**. The power is usual for migration between regions.",
            "For the power, choose how to find beta: **by mean distance**, as ASPIC does, or **most likely**.", "Tick **Model moves inside areas too** only if the flows have them.", "Choose **Fit the model**.")
    d.figure("distance-model", "A distance model of moves between UK districts in 2010", 7.4)
    d.p("**Beta** is the strength of the distance effect: the larger, the shorter the moves. **R²** is the share of the variation between flows that the model reproduces, and *movers the model misplaces* is the share that would have to change their origin or destination to match the model. The lists show the pairs with the most movers beyond and below the model. **Save model…** writes the results, and **Save all pairs…** every pair with its movers, model and distance.",
        "The model takes up to 4,000 places. For larger maps, use the zones of a run.")
    d.h3("Method: doubly constrained interaction model", "m-model")
    d.p("This is the model of Wilson (1970), calibrated as in the programs SPAINT and ASPIC (Stillwell 1983). The movers expected from *i* to *j* are")
    d.equation(sub("M", "ij"), " = ", sub("A", "i"), sub("O", "i"), sub("B", "j"), sub("D", "j"), " f(", sub("d", "ij"), ")     with     f(d) = ", sup("d", "−β"), t("  or  "), "f(d) = ", sup("e", "−βd"))
    d.p("*O* and *D* are the observed totals out of and into each place. The balancing factors *A* and *B* make the model keep them, and are found by turns until they no longer change:")
    d.equation(sub("A", "i"), " = ", frac("1", total("j", sub("B", "j") + sub("D", "j") + t("f(") + sub("d", "ij") + t(")"))), t("          "), sub("B", "j"), " = ", frac("1", total("i", sub("A", "i") + sub("O", "i") + t("f(") + sub("d", "ij") + t(")"))))
    d.bullets("**By mean distance, as ASPIC:** beta is the value for which people move as far on average in the model as they really did.", "**Most likely:** beta is the value with the highest Poisson likelihood. For the power this makes the mean *logarithm* of distance right. For the exponential decay both ways give the same beta.")
    d.p("For UK districts in 2001 the two ways give 1.508 and 1.623. The misplaced share is the index of dissimilarity, half the sum of all differences as a percentage of the movers. R² is the squared correlation between movers and model over all pairs. The distance between two zones is the average over all pairs of their areas. With ASPIC's own data for 12 regions the program gave the same beta, 3.010528, and the same R².")

    d.h2("Effect of the zones on migration", "scale-section")
    d.p("Indicators depend on the number of zones and on where they lie. **Effect of the zones** shows how much ({scale-effects}).")
    d.steps("Choose **random** zonings, or all zonings of one of your runs.", "For random ones, set the range of numbers of zones, the step, and how many zonings to make for each.", "Choose the distance model to fit to each zoning, or none, which is quicker.",
            "Choose **Compare zonings**, and then an indicator to see.")
    d.figure("scale-effects", "Migration intensity from 20 to 400 zones: the more zones, the more moves cross a border", 7.4)
    d.p("The line is the mean, the dark band the middle half of the zonings and the light band all of them. A wide band means that the indicator depends strongly on where the borders run. **Save summary…** writes the spread for each number of zones, and **Save all values…** a row for every zoning.")
    d.h3("Method: many random zonings", "m-scale")
    d.p("As in the IMAGE Studio (Stillwell, Daras and Bell 2018), many random zonings are made for each number of zones, and all indicators and the model are worked out for each. On maps of up to 64 areas every possible zoning has the same chance, if they can be counted. On larger maps zones are grown: random areas start the zones, which then take neighbouring areas at random, one at a time. Some zonings are then more likely than others, and the app says so.",
        "For intensity, effectiveness and the net migration rate, a line is fitted through the means, following Rees and others (2017), from 20 zones on:")
    d.equation("mean = a + b ", sub(t("log", True), "10"), " K")
    d.p("In the UK data, intensity rises in a nearly straight line, while effectiveness changes little.")

    d.h2("Zones that keep moves inside", "moves-section")
    d.p("The goal **Moves kept inside** looks for zones that people rarely move out of, like travel-to-work areas ({goal-moves}).")
    d.steps("Add flows, and under *Goals* choose **Moves kept inside** and the flows.", "Keep **Count only what exceeds chance** ticked, unless you add a criterion of equal totals.", "Set the number of zones, or choose **Find it for me** to see the curve.", "Choose **Design zones**.")
    d.figure("goal-moves", "The goal of keeping moves inside", 7.2)
    d.figure("moves-inside", "Eight zones of the UK that keep 61.5% of moves inside, where chance would give 16.2%", 14)
    d.p("The table shows, for each zone, how many of those who leave its areas stay in the zone, and how many of those who reach its areas come from the zone. If you ask for many more zones than the flows support, the extra ones become as small as allowed. Add equal totals to prevent that. Flows that a run or study was made with cannot be removed, because its results depend on them.")
    d.h3("Method: modularity", "m-moves")
    d.p("A large zone keeps many moves wherever its borders run. So the goal takes off the share expected inside if everyone left and reached the same areas, but at random. With *W* movers between areas in all, *W* inside each zone, and *O* and *I* the movers out of and into the areas of the zone:")
    d.equation("Q = ", total("z", inside(frac(sub("W", "zz"), "W") + t(" − ") + frac(sub("O", "z") + t(" ") + sub("I", "z"), sup("W", "2")))), t("          "), "S = 1 − Q")
    d.p("*Q* is the modularity of a network with directions (Leicht and Newman 2008), which Farmer and Fotheringham (2011) used for functional regions. With **Count only what exceeds chance** off, the score is only the share of moves between zones; one zone then takes nearly everything. Moves inside single areas are left out, because no zoning changes them.")

    # 6 ---------------------------------------------------------------------------
    d.h1("Saving and sharing")
    d.h2("Exporting a zoning")
    d.p("In the results, choose **Export…** ({export-zoning}).")
    d.figure("export-zoning", "Exporting a zoning", 8)
    d.table("exports", "What can be exported", (4.2, 11.3), ("Choice", "Contents"), [
        ("Zones, merged into single shapes", "One shape for each zone, with the number of areas and totals of the fields used as goals. Take care with confidential data if zones are small."),
        ("Areas, with their zone numbers", "`AreaID` and `ZoneID` for every area, and no other field. Join it to your own data by the area code.")])
    d.p("Formats are GeoPackage, shapefile, GeoParquet and CSV without shapes. Shapefiles cut field names to 10 characters. GeoParquet works for about 50 common coordinate systems and the UTM zones; use another format for the rest.")
    d.p("*Method.* Zones are merged by removing the borders between their areas. No corner is moved, so merged zones fit the original map exactly.")
    d.h2("Opening a project in a GIS")
    d.p("A project is a GeoPackage, so QGIS and other GIS programs open it directly. The layer `areas` holds the map and your fields. Each result is a layer too: `zones_run_1` is the best zoning of run 1, `zones_run_1_rank_2` the second best, and so on, with the fields `area_id` and `zone_id`. Look, but do not edit: changes to the layers can break the results.")
    d.h2("Sharing a whole project", "copies")
    d.p("**Export project…** in the top bar saves a copy to pass on ({export-project}).")
    d.figure("export-project", "Exporting a project without its source data", 9.5)
    d.bullets("**Full**: everything, with your source data.", "**Lite**: the map, area codes, settings, migration flows and results, without your fields. Whoever has the original data can add it again.", "**Both**: two files.")
    d.p("A lite copy can hold the totals of the zones shown on the map, and warns about small totals and zones with only one area. It keeps only the best zoning of each run and study, unless you ask for all.")
    d.note("**Why a lite copy keeps only the best zonings.** On a small map, the source data can be worked out from the scores of many zonings. In a test with 25 areas and 2,000 zonings, area populations were recovered to within about 1%. Dinur and Nissim (2003) describe the general problem. A lite copy still holds the migration flows and the names of your fields. The app's warnings do not replace the rules of your data provider.")
    d.h2("Repeating and reporting results")
    d.p("Every run records its settings, seed and the version of the app, so it can be repeated. When you report zones, state the version, the goals and their weights, the number of zones, the fewest areas, compactness, the number of starts and the seed. With a graphics card, also name the card.")

    # 7 ---------------------------------------------------------------------------
    d.h1("The assistant")
    d.h2("What it is for", "assistant-section")
    d.p("The assistant is a conversation inside the app. You say what you need in plain words. It finds public data for the United Kingdom, makes the project or adds to the one that is open, designs zones, measures migration and discusses the results with you. For example:")
    d.bullets("*\"Group small areas in Leeds into 12 zones with about the same population.\"*", "*\"Which census variables can I add to this map?\"*", "*\"Which areas gain and lose most people?\"*")
    d.p("It is optional. Without a model it does nothing, and the rest of the app works as before.")
    d.h2("Choosing a model", "model-choice")
    d.p("The assistant needs an AI model, which you choose yourself. Open it with **Ask the assistant…** on the first screen, or with the tab **Assistant** at the top left of a project. Then choose **Choose a model…**, or later **Change** ({assistant-settings}).")
    d.figure("assistant-settings", "Choosing the model of the assistant", 8.5)
    d.table("services", "Where the model can run", (5.2, 10.3), ("Service", "What you need"), [
        ("LM Studio (the usual choice), Ollama", "The program on your own computer. Start it yourself, load a model that can use tools, with a context of at least 16,000 tokens, and turn on its local server. No key is needed. In our tests Qwen4 35B answered nearly all questions well; the smaller Qwen3.5 9B got about three in four right, so check its work."),
        ("Claude, OpenAI, Gemini", "An account with that company and a key from its website. It may charge you."),
        ("OpenRouter", "An account at openrouter.ai, credit there, and a key. One key gives models of many companies; some are free, with limits. The list shows only models that can use tools. OpenRouter passes your messages on to the company that runs the model. Its privacy settings decide which companies may get them."),
        ("Another service like OpenAI", "Its address, which must begin with `https://` unless it is on this computer, and a key if it asks for one.")])
    d.p("Choose the service. LM Studio comes first, and the model loaded there is filled in. Enter the key if there is one, choose a model and press **Test**. It checks that the model answers and can use tools. Then choose **Save**. Keys are kept in the key store of Windows, not in a file or a project. **Remove the saved key** takes one out again; do this before you remove the app from the computer.")
    d.note("**Who sees your data.** With an online service, your messages and what the tools find, such as names of files and fields, totals and zones, go to that service. With a model on your own computer, only the requests for public data leave it. Use such a model for confidential data.")
    d.h2("Starting from a question")
    d.steps("Choose **Ask the assistant…** on the first screen and write what you need.", "The assistant looks for data and shows them on a card ({assistant-offer}). Each file is listed with its source, date and licence. **Source** opens the address in your browser.",
            "Untick what you do not want, and choose **Download**, or **No, thanks**. Nothing is downloaded before that. A new project needs at least the boundaries and one variable.",
            "The assistant makes the project and designs the zones. Map and results appear beside the conversation ({assistant}).", "Go on with one of the suggested answers, or write your own.")
    d.h3("Choosing a task topic", "jobs-section")
    d.p("Above the message box is the list **Task topic**. A topic gives the assistant a guide: which methods to use, how to read the results and what to avoid. Choose one, and write your question as well or just choose **Send**. With *Any question* the assistant looks for the right page itself.")
    d.figure("task-topic", "Choosing a task topic", 6.4)
    d.table("jobs", "The task topics, and the methods behind them", (5.2, 10.3), ("Task topic", "Methods"), [
        ("Zones of areas that are alike", "Similar values, number of zones; see {m-similar} and {m-bic}"),
        ("Zones with equal shares of people, work or money", "Equal totals, compact shapes; see {m-equal}"),
        ("Rates of rare cases", "Similar rates, and the test with shuffled maps; see {m-rates} and {m-bic}"),
        ("Regions that people rarely move out of", "Moves kept inside, migration indicators; see {m-moves}"),
        ("Places that gain and lose people", "Migration indicators, distance model; see {m-indicators} and {m-model}"),
        ("Do the results depend on the zones?", "Certainty of borders, every possible zoning, effect of scale; see {m-borders}, {study-section} and {m-scale}")])
    d.p("Most methods serve several topics, and several goals can be combined in any of them ({several}).")
    d.figure("assistant-offer", "The card that asks before anything is downloaded", 6.2)
    d.figure("assistant", "Twelve zones of Leeds, made from one sentence", 15)
    d.p("Each step of the work is listed with a tick. A dash means that a step did not work; rest the pointer on it to read why. The assistant often corrects itself and goes on. **Stop** ends its work, and **New chat** begins again. Projects and data stay.")
    d.h2("Adding data to a project", "assistant-add")
    d.p("Open a project, also one from a map of your own, and choose **Assistant**. Ask for a variable, or ask which census variables there are. The second gives a list of the topics of the Census 2021 ({census-list}). Open a topic, tick what you need and choose **Get**. In an open project the card then offers exactly what you ticked, each as its own field. A variable that the project has already is left out. For a share, tick the total as well, to divide by.")
    d.figure("census-list", "Choosing census variables from the list", 6.4)
    d.table("sources-uk", "Public data that the assistant can find", (3.6, 6.4, 5.5), ("Data", "Contents", "Places"), [
        ("Boundaries", "Output areas, LSOAs, MSOAs, districts, and counties with unitary authorities", "The first three for England and Wales, the others for the UK"),
        ("Variables", "Datasets of Nomis: census, population estimates, work, benefits and more", "Depends on the dataset; the card says for how many areas there are no data"),
        ("Moves", "People who moved between districts in the year to June 2025", "England and Wales, districts of 2023")])
    d.p("All are published by the Office for National Statistics under the Open Government Licence v3.0. The files are kept in `ZDS Studio\\Data` in your documents, with a table `sources.csv` that lists what they are, their addresses and their licence. Say where they come from when you publish results.",
        "The areas of the project need official codes, as their area code or in a field. The present codes, such as `E01011264`, and the older district codes, such as `00DA`, are both known.")
    d.h2("Working together with the panels")
    d.p("The assistant and the *Design* tab share their settings:")
    d.bullets("After a design by the assistant, the *Design* tab shows the settings that it used. **Settings** beside a step brings back those of that step.", "What you change in the tab is told to the assistant with your next message. It takes from there whatever you do not mention, so *\"run it with 12 zones\"* keeps your other choices.",
              "If you change something while it works, your settings are kept, and a message says so.", "After it has measured migration, the *Migration* panel shows the same. **Show** beside a step brings it back.")
    d.h2("Checking the assistant", "assistant-check")
    d.bullets("**Read the card.** The name of a field is chosen by the model. The text beside it, such as *Total, All Ages*, says what the data really are.", "**Compare with the panels.** *Runs* and *Migration* show the figures of the engine itself. The model can misread them.",
              "**Look at the settings.** The model picks goals and weights. **Settings** shows them.", "**Models differ.** Small ones make more mistakes and may need simpler questions.")
    d.p("If fields turn out to be wrong, remove them as described in {remove-section}.")
    d.h3("Method: finding and matching data", "m-data")
    d.p("The model only chooses; ZDS Studio itself does the rest. It asks only the [Open Geography portal](https://geoportal.statistics.gov.uk) for boundaries, [Nomis](https://www.nomisweb.co.uk) for variables and the [ONS website](https://www.ons.gov.uk) for moves. The model cannot name any other address.",
        "**Boundaries.** Small areas are those of the Census 2021, with borders simplified by the ONS. Districts and counties change over time. For these, the app compares the codes of the variable with the boundaries of several years and takes the year with the fewest areas without data. Shapes are in British National Grid.",
        "**Variables.** Each is a count for every area, matched by code. If several categories are chosen, such as *bad* and *very bad* health, their counts are added. Figures that the source holds back stay empty, and a field with empty values cannot be a goal. Ten districts whose code changed after small border changes are matched by either code. Old district codes are translated with the ONS list of 2011.",
        "**Safeguards.** A variable without a chosen category is refused, as it would silently be the total. A field with the same numbers as one that is there is not added, since it is the same or has a wrong name. For one message, at most three downloads are offered, and the assistant is stopped when the same step fails four times in a row. New projects can have up to 40,000 areas.",
        "**Calculations.** Zones, scores, rates and indicators are worked out by the engine with the methods in this manual. The same settings and seed give the same zones as by hand.")

    # 8 ---------------------------------------------------------------------------
    d.h1("Working with an AI program")
    d.h2("From another program", "agents")
    d.p("The assistant of the previous chapter is part of the app. The other way round, an AI program such as Claude, Codex or LM Studio can use ZDS Studio for you. You ask in plain words, for example:")
    d.bullets("*\"Divide the districts in this map into 12 zones with equal population. Which zone is Leeds in?\"*", "*\"Group the districts of England and Wales into 10 regions with similar populations that people rarely move out of.\"*")
    d.p("The program looks at your files, makes a project, designs the zones and answers. You can open the project in ZDS Studio, to see the zones on the map and to go on by hand. This is optional, and ZDS Studio never starts an AI program itself.",
        "The files must be on your computer: only the assistant in the app can find and download data ({assistant-section}). The least it needs is a map of areas and one variable. Flows are needed only for questions about migration.")
    d.h2("Connecting")
    d.p("The AI program starts ZDS Studio in the background, by a standard called MCP. It needs the full path of `zds-studio.exe`, in the folder that you chose in the setup. To find it, search for ZDS Studio in the Start menu, choose *Open file location*, right-click the shortcut and choose *Properties*. Replace `PATH` below with that path.")
    d.p("**Claude Code** and **Codex**: type one of these lines in a terminal.")
    d.code("claude mcp add zds -- \"PATH\" mcp\ncodex mcp add zds -- \"PATH\" mcp")
    d.p("**LM Studio** and other programs with an `mcp.json` file: add this entry. Write each `\\` of the path twice. Load a model that can use tools.")
    d.code('{\n  "mcpServers": {\n    "zds": { "command": "PATH", "args": ["mcp"] }\n  }\n}')
    d.p("Projects are saved in the folder `ZDS Studio` in your documents. For another folder, add `--folder` and its path after `mcp`.")
    d.h2("What it can do")
    d.table("agent-tools", "What an AI program can do with ZDS Studio", (4.2, 11.3), ("Task", "Contents"), [
        ("Look at files", "Fields, sheets and examples of maps and tables; whether the codes of two files fit"),
        ("Make a project", "From a map or part of it, with tables and flows added"),
        ("Design zones", "The four kinds of goal of the app, alone or together; a suggested number of zones; every possible zoning of a small map"),
        ("Migration", "Indicators of areas or zones; how they depend on the number of zones"),
        ("Results", "Which zone an area is in; how certain borders are; exports of zones and tables"),
        ("Guide", "Pages on six task topics and all methods, which the program opens when it needs them")])
    d.p("It can write only in its own folder. It never deletes or replaces a file, and only reads projects that are kept elsewhere.")
    d.h2("Checking the answer", "agent-check")
    d.bullets("**Check the choices.** The program picks fields, goals and weights. Ask it to state them, or open the project: every run records its settings.",
              "**Check the data.** Ask which file, year and direction of flows it used.", "**Models differ.** Small local models make more mistakes, such as a wrong choice of areas.")
    d.note("**Who sees your data.** ZDS Studio works on your computer, but the AI program passes answers of ZDS Studio, with some of your data, to its model. With a cloud service they leave your computer. For confidential data, use a model that runs on your own computer, such as in LM Studio.")
    d.p("*Method.* The AI program chooses the settings, and the engine of ZDS Studio does all calculations with the methods in this manual. The same settings and seed give the same zones as in the app.")

    # 9 ---------------------------------------------------------------------------
    d.h1("Problems and answers")
    d.table("problems", "Common problems", (5.4, 10.1), ("Problem", "What to do"), [
        ("Windows warns about the setup file", "The installer is not signed. See {install}."), ("The window stays empty after installing", "WebView2 may be missing or damaged. Install the *Evergreen* runtime from Microsoft, and start the app again."),
        ("The street map does not appear", "Check the internet connection, and that the map has a coordinate system. Everything else works without it."),
        ("*Design zones* is grey", "Read the line above it. Usually a field has not been chosen."), ("The map has separate pieces", "Tick *Link islands to their nearest neighbour*, or ask for at least as many zones as pieces."),
        ("A field cannot be chosen", "It has missing or non-numeric values, and their number is shown beside it. Correct the table and add it under a new name."), ("A table does not match the map", "Compare the codes. Spreadsheets often drop zeros at the start of a code."),
        ("The CSV is \"not UTF-8 text\"", "Save it again in Excel as *CSV UTF-8*."), ("Zones are ragged", "Raise *Compact shapes*, for example to 0.3."), ("Some zones are tiny", "Raise *Fewest areas in a zone*, or add a goal of equal totals."),
        ("One goal of several does badly", "Raise its weight. See {several}."), ("Results differ from an earlier version", "The search improves between versions. Old results stay in the project; each run says which version made it."),
        ("The project file is large", "Every zoning is kept. Use fewer random starts, or make a lite copy to pass on."), ("The assistant does not answer", "Press **Change** and then **Test** to see why. LM Studio and Ollama must be open with a model loaded. See {model-choice}."), ("The assistant stops or repeats itself", "Ask for one thing at a time, or start a new chat. A larger model helps most."),
        ("Indicators say *no data*", "The flows have no moves inside areas, or no population was chosen.")])

    # A ---------------------------------------------------------------------------
    d.h1("Migration indicators", "A")
    d.p("*M(ij)* are the movers from *i* to *j*, *M* is their sum, *n* the number of areas or zones, *N* = *n*(*n* − 1) the number of possible flows, *P* the population, *O* outflow, *D* inflow, and *p(ij)* = *M(ij)* ÷ *M*. Unless stated, only moves *between* places count.")
    Mij, pij = sub("M", "ij"), sub("p", "ij")
    d.table("global", "Indicators of the whole map", (5.0, 3.6, 6.9), ("Indicator", "Short name", "Definition"), [
        ("Population", "`G_Pop`", "All people"), ("Area", "`G_Area`", "Total area"), ("Population density", "`G_PopD`", "All people ÷ total area"), ("Mean population density of zones", "`G_MeanPopD`", "Mean of the densities, each place counting the same"),
        ("Movers between zones", "`G_TFlows`", ("M = ", total("ij", Mij))), ("Mean flow", "`G_MeanMF`", "M ÷ N"), ("Median, largest and smallest flow", "`G_MedMF`, `G_MaxMF`, `G_MinMF`", "Over all N possible flows, those without movers as 0"),
        ("Crude migration intensity", "`G_CMI`", "100 M ÷ P"), ("Aggregate net migration", "`G_NM`", (total("i", size(sub("D", "i") + t(" − ") + sub("O", "i"))),)), ("Aggregate net migration rate", "`G_NMR`", "100 × half the net migration ÷ P"),
        ("Migration effectiveness index", "`G_MEI`", "100 × net migration ÷ 2M"), ("Mean distance: between, within, all", "`G_MeanMDBetween`, `…Within`, `…All`", "Mean over all people who moved"), ("Median distance: between, within, all", "`G_MedMDBetween`, `…Within`, `…All`", "The distance that half of the people moved less than"),
        ("Coefficient of variation", "`G_CoV`", "Standard deviation of the N flows ÷ their mean"), ("Index of connectivity", "`G_IoC`", "Share of the N flows with at least the chosen number of movers, in %"),
        ("Index of inequality", "`G_IoI`", (frac("1", "2"), total("ij", size(pij + t(" − ") + frac("1", "N"))))), ("Theil index", "`G_Theil`", (total("ij", pij + t(" ln", True) + inside(t("N ") + pij)),))])
    d.table("local", "Indicators of each area or zone", (5.0, 4.4, 6.1), ("Indicator", "Short name", "Definition"), [
        ("Population, density, area", "`L_Pop`, `L_PopD`, `L_Area`", "Of the place"), ("Movers inside, and rate", "`L_IntFlow`, `L_IntRate`", "Moves inside the place; per 100 people"), ("Inflow, and rate", "`L_InFlows`, `L_InR`", "D; 100 D ÷ P"), ("Outflow, and rate", "`L_OutFlows`, `L_OutR`", "O; 100 O ÷ P"),
        ("Mean, median and largest inflow", "`L_MeanInMF`, `L_MedInMF`, `L_MaxInMF`", "Over the n − 1 other places"), ("Mean, median and largest outflow", "`L_MeanOutMF`, `L_MedOutMF`, `L_MaxOutMF`", "Over the n − 1 other places"),
        ("Net migration, and rate", "`L_NMB`, `L_NMR`", "D − O; 100 (D − O) ÷ P"), ("Turnover, and rate", "`L_Turn`, `L_TurnR`", "D + O; 100 (D + O) ÷ P"), ("Churn, and rate", "`L_Churn`, `L_ChurnR`", "Turnover + moves inside; per 100 people"),
        ("Migration effectiveness", "`L_MEI`", "100 (D − O) ÷ (D + O)"), ("Variation of outflows and inflows", "`L_CoVi`, `L_CoVj`", "Standard deviation ÷ mean"), ("Inequality of outflows and inflows", "`L_IMIi`, `L_IMIj`", "As for the whole map, over the flows of the place"),
        ("Index of connectivity", "`L_IoC`", "Share of its 2(n − 1) flows with at least the chosen number of movers, in %"), ("Mean and median distance of inflow", "`L_InMeanMD`, `L_InMedMD`", "Over the people who came"), ("Mean and median distance of outflow", "`L_OutMeanMD`, `L_OutMedMD`", "Over the people who left")])

    # B ---------------------------------------------------------------------------
    d.h1("Statistics of a study", "B")
    d.p("*x* and *y* are the two values compared, taken for each zone, *K* the number of zones and *n* the number of areas. Correlations and slopes need at least three zones.")
    dx, dy = inside(sub("x", "z") + t(" − ") + bar("x")), inside(sub("y", "z") + t(" − ") + bar("y"))
    d.table("statistics", "Statistics of each zoning", (3.9, 4.0, 7.6), ("Statistic", "Column in the file", "Definition"), [
        ("Score", "`score`", "As for a design ({goals})"), ("Border between zones", "`border_length`", "Total length, in units of the map"), ("Combined", "`combined`", "Score with compactness; decides which zoning is best"),
        ("Pearson correlation", "`pearson`", ("r = ", frac(total("z", dx + dy), root(total("z", sup(dx, "2")) + total("z", sup(dy, "2")))))), ("Spearman correlation", "`spearman`", "Pearson correlation of the ranks; equal values share a rank"),
        ("Regression slope", "`slope`", ("b = ", frac(total("z", dx + dy), total("z", sup(dx, "2"))))), ("Regression R²", "`r_squared`", (sup("r", "2"),)), ("Weighted versions", "`pearson_weighted`, `slope_weighted`", "The same, with each zone counting by its total of the size field"),
        ("Between zones", "`between_share_x`, `between_share_y`", "Between-zone sum of squares of the areas ÷ total sum of squares"),
        ("Intraclass correlation", "`intraclass_x`, `intraclass_y`", (frac(sub("MS", "between") + t(" − ") + sub("MS", "within"), sub("MS", "between") + t(" + (") + sub("k", "0") + t(" − 1) ") + sub("MS", "within")),)),
        ("Variation in size", "`size_variation`", "Standard deviation of the zones' totals ÷ their mean")])
    d.p("*MS* are the mean squares between and within zones of a one-way analysis of variance, and *k*₀ is the usual average size for groups of unequal size:")
    d.equation(sub("k", "0"), " = ", frac("1", "K − 1"), inside(t("n − ") + frac(total("z", sup(sub("n", "z"), "2")), "n")))

    # C ---------------------------------------------------------------------------
    d.h1("Command line", "C")
    d.p("The program `zds` does the same work without a window, for scripts and large jobs. It is built from the source code ({source}). Add `--help` to any command for all its options.")
    d.table("commands", "Commands for projects: zds project …", (3.4, 12.1), ("Command", "What it does"), [
        ("`new`", "Make a project by copying in a map"), ("`join`", "Add fields from a CSV or Excel table, or a map file"), ("`info`", "Show the data, scenarios and runs"), ("`run`", "Design zones and keep every zoning"), ("`borders`", "How certain borders are"), ("`study`", "Study every possible zoning"),
        ("`flows`", "Add migration flows"), ("`indicators`", "Migration indicators for areas or zones"), ("`model`", "Fit the distance model"), ("`scales`, `scale-zoning`", "Effect of the zones; write one of the random zonings"), ("`export`", "Write one zoning as CSV, GeoPackage, shapefile or GeoParquet"), ("`copy`", "Full and lite copies of a project")])
    d.p("An example from map to zones, with two goals and islands linked:")
    d.code("zds project new study.gpkg --map map.shp --id CODE --fields POP,SICK\nzds project run study.gpkg --name first --link-islands --zones 40 \\\n    --equal POP=50 --similar SICK/POP=50 --compactness 0.1 --runs 200\nzds project export study.gpkg --run 1 --merged -o zones.gpkg")
    d.p("And for migration:")
    d.code("zds project flows study.gpkg moves_2010.csv --name 2010 --population POP\nzds project indicators study.gpkg --flows 2010 --run 1 -o indicators.csv\nzds project model study.gpkg --flows 2010 --most-likely\nzds project scales study.gpkg --flows 2010 --from 10 --to 200 -o scales.csv")
    d.p("The command line starts with 20 random starts and no compactness, unlike the app, so give both options to repeat a design made in the app.")

    # D ---------------------------------------------------------------------------
    d.h1("From input files to results", "D")
    d.table("chain", "What goes in and what comes out of each step", (3.4, 5.6, 6.5), ("Step", "In", "Out"), [
        ("New project", "Map (`.shp`, `.geojson`, `.parquet`)", "Project (`.gpkg`)"), ("Add fields", "Tables (`.csv`, `.xlsx`), maps", "More fields in `areas`"), ("Neighbours", "Map; table of links (`.csv`)", "Links in the project; table of links (`.csv`)"),
        ("Design zones", "Goals and settings", "A run: zonings in `zones_run_…` layers; export as `.gpkg`, `.shp`, `.parquet`, `.csv`"), ("Every possible zoning", "Goals and two values, up to 64 areas", "A study: layers `zones_study_…`; statistics (`.csv`); borders (`.csv`, `.geojson`)"),
        ("Migration", "Flows (`.csv`, `.xlsx`)", "Indicators and flows as tables or map layers; model and all pairs (`.csv`)"), ("Effect of the zones", "Flows, and random zonings or a run", "Summary and all values (`.csv`)"), ("Export project", "Project", "Full and lite copies (`.gpkg`)")])
    d.p("For programmers, the tables whose names start with `zds_` hold settings, links, scores and zones. The most useful is `zds_zoning (run_id, rank, area, zone)`, where `area` is the `fid` of `areas` and `rank` 1 is the best zoning of a run. The file `ARCHITECTURE.md` of the source code describes them all.")

    # E ---------------------------------------------------------------------------
    d.h1("Sources", "E")
    d.p("The first list was used in building ZDS Studio, in full or in the parts that matter here. Works in the second list are cited for their ideas, but only their abstract, or other papers that cite them, were read. Check those before you cite them yourself.")
    d.h2("Data and licence")
    d.p("The demos, and the data that the assistant downloads, contain National Statistics data and OS data © Crown copyright and database right 2026, under the [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/). Street maps come from OpenFreeMap, © OpenMapTiles, with data from OpenStreetMap. ZDS Studio is open source under the MIT or Apache 2.0 licence, at your choice.")
    d.h2("Read in full or in part")
    d.bullets("Daras, K. (2005). *An information statistics approach to zone design in the geography of health outcomes and provision*. PhD thesis, University of Newcastle.",
              "Daras, K. (2014). *IMAGE Studio 1.4.2 User Manual*. School of Geography, University of Leeds.",
              "Rees, P. and others (2017). The impact of internal migration on population redistribution: an international comparison. *Population, Space and Place* 23, e2036. [doi.org/10.1002/psp.2036](https://doi.org/10.1002/psp.2036)",
              "Simon, F., Tittmann, P. and Trinks, M. (2011). Counting connected set partitions of graphs. *Electronic Journal of Combinatorics* 18(1), P14. [arxiv.org/abs/1005.1726](https://arxiv.org/abs/1005.1726)",
              "Stillwell, J., Daras, K. and Bell, M. (2018). Spatial aggregation methods for investigating the MAUP effects in migration analysis. *Applied Spatial Analysis and Policy* 11, 693–711. [doi.org/10.1007/s12061-018-9274-6](https://doi.org/10.1007/s12061-018-9274-6)",
              "Stillwell, J. *ASPIC*, source code of the program.")
    d.h2("Known from abstracts or from other papers")
    d.bullets("Bell, M. and others (2002). Cross-national comparison of internal migration: issues and measures. *Journal of the Royal Statistical Society A* 165(3), 435–464.",
              "Dinur, I. and Nissim, K. (2003). Revealing information while preserving privacy. *PODS 2003*, 202–210. [doi.org/10.1145/773153.773173](https://doi.org/10.1145/773153.773173)",
              "Farmer, C. J. Q. and Fotheringham, A. S. (2011). Network-based functional regions. *Environment and Planning A* 43(11), 2723–2741. [doi.org/10.1068/a44136](https://doi.org/10.1068/a44136)",
              "Kirkpatrick, S., Gelatt, C. D. and Vecchi, M. P. (1983). Optimization by simulated annealing. *Science* 220, 671–680.",
              "Leicht, E. A. and Newman, M. E. J. (2008). Community structure in directed networks. *Physical Review Letters* 100, 118703. [doi.org/10.1103/PhysRevLett.100.118703](https://doi.org/10.1103/PhysRevLett.100.118703)",
              "Marler, R. T. and Arora, J. S. (2005). Function-transformation methods for multi-objective optimization. *Engineering Optimization* 37(6), 551–570. [doi.org/10.1080/03052150500114289](https://doi.org/10.1080/03052150500114289)",
              "Openshaw, S. (1977). A geographical solution to scale and aggregation problems in region-building, partitioning and spatial modelling. *Transactions of the Institute of British Geographers* 2(4), 459–472.",
              "Openshaw, S. and Taylor, P. J. (1979). A million or so correlation coefficients. In Wrigley, N. (ed.), *Statistical Applications in the Spatial Sciences*. Pion, London, 127–144.",
              "Robinson, A. H. (1956). The necessity of weighting values in correlation analysis of areal data. *Annals of the Association of American Geographers* 46(2), 233–236.",
              "Stillwell, J. (1983). *SPAINT: a computer program for spatial interaction model calibration and analysis*. Computer Manual 14, School of Geography, University of Leeds.",
              "Wilson, A. G. (1970). *Entropy in Urban and Regional Modelling*. Pion, London.")
