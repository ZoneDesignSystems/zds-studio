# Methods

How ZDS Studio designs zones and measures migration, with trial results. Chapters 3 to 5 and
the appendices of the [user manual](ZDS_Studio_User_Manual.pdf) explain the same with equations.

## Search

Each run grows random contiguous zones, then moves border units between zones for
as long as that improves the objective, in the spirit of Openshaw's Automated
Zoning Procedure. Runs are independent and the best is kept. The result is a good
local optimum, not a proven best.

Criteria are measured in different units, so each is compared with its average over ten
random zonings. A result of 0.4 on a criterion means 60% better than random. Fields kept
similar are also standardised to z-scores.

Criteria also differ in how much they can gain. With 20 zones of UK districts, equal
totals can get rid of nearly all gaps, but the best zones for keeping moves inside score
only 14% better than random. So when criteria are mixed, a short search first finds how
good each can get alone, and weights apply to that possible gain. With equal weights,
moves then got 80% of their possible gain, against 55% without this, while equal totals
went from 99% to 88%. Bringing goals to a similar size before adding them up is usual
(Marler and Arora, [2005](https://doi.org/10.1080/03052150500114289); only the abstract
was read). Measuring from random zonings to the best of each criterion alone is our own
choice. The results show each criterion's part of its possible gain. Runs made before this
keep their scores and plain weights; new designs use the new way.

Mixing is a compromise: a criterion seldom does as well as alone, and equal weights do
not promise equal parts. Raise the weight of what matters most. Criteria that are strongly
correlated reinforce each other, and the desktop app points this out. For equal totals with
squared gaps, the app's "better than random" speaks of the typical (root mean square) gap.

Half the runs start instead from many small zones, merging the neighbours that cost
least. This finds strong patterns that moving single units misses.

The best fifth of the starts, up to 32, are then improved by simulated annealing: moves
that make things worse are also accepted, by chance, and less often as it cools. This
leads out of local optima. On the demo with 20 starts, scores were 2% to 6% better for
similar values and rates, and 11% to 35% better for equal totals, for up to about a second
more. Zones can become less compact: in one demo run the score improved by 8% and borders
grew by 17%. Raise the compactness if that matters. Turn it off with `--no-annealing`, or "Improve the best starts" in the app. It is
not used to choose the number of zones, because there it finds more luck than the
shuffled maps below can correct for.

The same starts are then improved by solving small groups of neighbouring zones exactly. For
two or more zones with up to 24 areas in all, the program considers every way to redraw them
and keeps the best. Very hard groups are given up after a fixed number of steps, so results stay
repeatable. This never makes a result worse. It helps when zones are small: in 90 trials on parts of
the demo with 400 and 1,500 areas, and on top of annealing, scores were 1% to 3% better for
similar values and rates with 5 to 10 areas in a zone, and 7% to 9% better for equal totals. With 20 areas in a
zone it made little difference, and with 100 or more none. It takes up to a few seconds more. Turn it off with
`--no-exact-groups`, or "Solve small groups of zones exactly" in the app. It is not used to choose the
number of zones either. The [references](#references) have the background.

Every zoning gets a code that depends only on which areas are together, so the same zones found
twice are recognised. The program says how many different zonings the starts found, and how many
starts led to the best one. All results are kept, and repeats are marked. The more starts agree, the more likely
it is that nothing better exists, but it is never a proof. In 160 trials on pieces of the demo with 25 to 40
areas and 20 starts, the best was also the best of 3,000 starts in:

| Starts that found it | Best known |
|---|---|
| 1 | 32 of 50 |
| 2 | 30 of 37 |
| 3 | 39 of 41 |
| 4 or more | 31 of 32 |

On maps of 100 areas or more, all 20 starts gave different zonings, and more starts nearly always found
something better.

No move takes a zone below the fewest areas allowed. Starts that break the limit are mended
first: zones that are too small join the neighbour that costs least, and others are split
where that helps the goals most. On the demo, a limit of 3 made scores about 0.5% worse with
240 zones, and 9% to 12% with 2,000.

## Zones that keep moves inside

With migration or commuting flows in a project, "Moves kept inside" (`--keep-moves`) looks for zones that people rarely move out of, as in
travel-to-work areas. A large zone keeps many moves wherever its borders run. So the goal counts the share of moves inside zones, less the share
expected there if everyone moved from and to the same areas but at random. This is the *modularity* of the network of flows, which
[Farmer and Fotheringham (2011)](https://doi.org/10.1068/a44136) used for functional regions; for flows with a direction it is as in
[Leicht and Newman (2008)](https://doi.org/10.1103/PhysRevLett.100.118703). The score is 1 less the modularity.

- Moves inside areas are left out, since most tables lack them and no zoning changes them.
- The number of zones matters. In UK districts in 2001, 8 zones did best: 63% of moves stay inside, where chance would give 18%. "Find it for me" draws
  the curve. If you ask for many more zones than the flows support, the extra ones become as small as allowed; add equal totals to prevent that.
- "Count only what exceeds chance" can be turned off (`--plain-share`). One zone then takes nearly everything: 340 of the 406 districts with 20 zones.
- For each zone, the results show how many of those leaving its areas stay in it, and how many of those reaching them come from it.
- Flows that a run, curve or study was made with cannot be replaced or removed, because its results depend on them.

## Every possible zoning

A map of up to 64 areas can be studied whole: how many zonings there are, which is certainly the best, and
how much statistics depend on where the borders run (the aggregation part of the *modifiable areal unit
problem*). Use "Every possible zoning" in the app, or

    zds project study my.gpkg --name a --zones 4 --similar SICK/POP --x SICK/POP --y EMPLOYED/POP --size POP -o study.csv

- Up to a billion zonings are all visited. The best is then proven. On a computer with 32 threads this took 2 seconds
  for 7.5 million zonings (25 areas, 4 zones) and 18 for 110 million (30 areas, 4 zones).
- Of more, 100,000 are drawn at random, each zoning with the same chance. This was tried with up to 10^14 zonings. The
  program then tries to prove the best zoning for about a minute, and says whether it did. In 7 trials with 30 to
  50 areas it did so once.
- Some maps, mostly of 50 areas or more, are too wide even to count. Then it only looks for the best zoning.

For each zoning it works out:

| Column | Meaning |
|---|---|
| `score`, `border_length`, `combined` | as for a design; `combined` includes compactness and decides which is best |
| `pearson`, `spearman` | correlation of X and Y over the zones, from three zones up |
| `slope`, `r_squared` | regression of Y on X over the zones |
| `pearson_weighted`, `slope_weighted` | the same, with each zone counting by its total of the size field, such as population |
| `between_share_x`, `between_share_y` | share of the variance between areas that lies between zones |
| `intraclass_x`, `intraclass_y` | intraclass correlation, from a one-way analysis of variance |
| `size_variation` | coefficient of variation of the zones' totals of the size field |

A zone's X or Y is the total of the field divided by the total of the other field, or the mean over its areas if there is none.
Zones count equally in the other correlations and regressions, and areas count equally in the variance shares. The same correlation, regression and size
figures are given for the areas themselves.

To see the effect of scale as well, study several numbers of zones together: fill in "Also every number of zones
up to" in the app, or add `--up-to 8` to the command. Each number gets its own study, a chart shows the chosen
statistic for all of them, and the CSV file holds them all, with the number of zones in its first column.

The project keeps every zoning when there are up to 100,000. Otherwise it keeps the best 1,000 and a random 1,000,
and always the two with the lowest and highest value of each statistic. For work on what is typical, use the
rows marked `random`; the best ones are not typical. The app says roughly how much a study or run will add to the file: a
study of 25 areas at most about 68 MB, and 20 starts on the England demo about 10 MB. The spread of each statistic is always kept, over all zonings visited.

## How certain borders are

Many zonings are usually almost as good as the best. "Show how certain borders are" draws each border between areas thicker
the more of these good zonings have it. Good means at most 5% worse than the best (score with compactness), and can be set
from 1 to 20%. On the command line:

    zds project borders my.gpkg --run 1 --within 5 -o borders.geojson
    zds project borders my.gpkg --study 1 --within 5 -o borders.csv

- For a study that visited every zoning, the shares are exact.
- For a run they are estimated, by walks that move one area at a time among good zonings. They pass through worse ones when
  needed, without counting them. On maps of 20 to 30 areas the average error was below 1 percentage point in 33 of 36 trials and 3.7 at worst.
- The program gives the typical doubt: how much one half of the walks differs from the other. The error can be larger. With
  4 seconds of walking it was about 5 points on a map of 200 areas, 10 on 1,000 and 12 to 24 on all 33,755 of England.
  Short walks on large maps make borders look more certain than they are; "Look for longer" or `--effort 10` helps.
- A border that is certain here depends on the goals, the number of zones and the data being right. It says nothing about errors in the data.

## Number of zones

The usual BIC charges for each zone but not for having searched very many zonings, so
with a good search it finds "zones" in pure noise. Here the same search is also run on
maps with their values shuffled between areas (19 by default). The fit reached there is
luck. With *n* areas and *Z* zones,

    BIC = n (ln S - mean ln S_shuffled) + (Z - 1) ln n

where *S* is the within-zone sum of squares or the Poisson deviance; AIC charges 2 for
each zone in place of ln *n*. Estimating the spread from the data allows for rates that
vary more than Poisson. The program also reports how many shuffled maps, each with its
own best number of zones, look as patterned as the real one.

In trials on a 395-area map with 12 planted zones, the suggestion was 12 to 14 for a
strong pattern and 5 to 12 for a weak one. Treat it as a good region, not an exact
answer.

Each point of the curve owes something to the luck of its searches, which on large maps
can outweigh a hundred zones. So the program draws a smooth curve through the points and
suggests its lowest place. It also gives the range where the curve is higher by no more
than twice the usual distance of the points from it. With eight seeds on the demo it
suggested 194 to 241 zones, and every range held all the other suggestions. When
neighbouring zones have much the same values they cannot be told apart, and the
suggestion is then lower than the real number.

This correction is new here and has not been published or peer reviewed.

## Migration indicators and the distance model

### Where the IMAGE Studio differs from the published definitions

ZDS Studio follows the published definitions: Stillwell, Daras and Bell (2018), Rees and others (2017) and the IMAGE Studio
manual (Daras 2014). The code of the IMAGE Studio that was checked gives other values for some. The values here are for moves
between 426 districts.

| Indicator | Published, or usual | Old code | Published | Old |
|---|---|---|---|---|
| Aggregate net migration rate | Half the sum of absolute net changes, per 100 people | Without the half | 0.225 | 0.450 |
| Mean migration distance | Weighted by the number of movers | Average over all pairs, whoever moved | 97.4 km | 258.6 km |
| Median migration distance | Weighted in the same way | As above | 40.3 km | 228.4 km |
| Index of inequality | All pairs of zones | Leaves out pairs without movers | 0.650 | 0.452 |
| Theil index | All pairs of zones | Leaves out part of the sum for such pairs | 1.951 | 2.987 |
| Coefficient of variation | All pairs of zones | Leaves out pairs without movers | 5.231 | 5.193 |
| Mean flow | All pairs of zones | Only pairs with movers | 13.9 | 22.9 |

Crude migration intensity (4.27%) and the effectiveness index (5.28%) are the same in both. By reading alone, not by
running the old program:

- population density of the whole system is that of the last zone in the list;
- mean and median distance of inflows add up from one area to the next, because a list is never emptied;
- the local net migration rate has lost its sign, so gains and losses look alike;
- the local index of connectivity counts only destinations, and divides by twice the number of zones.

Published values that came from another version of the IMAGE Studio may well be right; only this code was checked.

The manual has slips of its own. The published meaning is used for these:

- Distance inside a zone is printed as √(Area × p × π). ASPIC uses √(Area ÷ π), the radius of a circle of that area, which is
  the right one; the printed one is π times as long.
- The Theil index (C.7, C.8) is printed with a logarithm inside a denominator. The code multiplies by it, which is right.
- The inequality index (C.6) is printed for counts. The code uses shares of all movers, so that it lies between 0 and 1.
- Connectivity (C.5) says "net flow > 0", but the text says "a migration flow involving one or more persons". The text is followed.

### The distance model

The model is the doubly constrained one of ASPIC by Prof John Stillwell, written anew from its formulas. With ASPIC's own way
of calibrating, it gives the numbers of `aspic.exe`: the same rounds, and beta to six decimals.

ASPIC has two habits that should not be copied into the normal calculation:

- **It adds 0.5 to every predicted flow**, a way of rounding that was right when flows were cut to whole numbers. With many
  small flows it distorts the fit: between the 426 districts it adds 90,738 movers to 2,507,727, and beta becomes 1.582
  where it is 1.509 without.
- **It stops early**, when balancing factors change by less than 1%. For the regions beta is then 3.0104 instead of 3.0085,
  and the worst total of a zone is 0.86% wrong. Strict stopping costs almost nothing today.

Three more points about the model:

- For zones made of areas, the ASPIC source means to average the distance over their areas, but looks up the same one distance (by the
  numbers of the zones, not of the areas) for every pair. ZDS Studio averages over the areas.
- R² and dissimilarity count only the pairs in the model. ASPIC also counts the empty pairs of a zone with itself when moves inside are left out.
- Beta makes the mean distance moved right, as in ASPIC. For exponential decay that is also the most likely beta (from the
  derivative of the Poisson likelihood). For power decay the
  most likely one makes the mean *logarithm* of distance right instead. Both are offered, with ASPIC's as the usual one. For the 406
  districts in 2001 they are 1.508 and 1.623; a separate search for the greatest likelihood gave the same 1.623. The second fits a little better (R² 0.745,
  not 0.734), but its mean distance is 89.8 km, where people moved 98.5.

## References

How far each source was read is noted, so that nothing is quoted on trust. *Passages* means that the parts used here were
read in the full text; *abstract* means only the abstract or a search summary, so check it before citing.

### Migration

1. Stillwell, J., Daras, K. and Bell, M. (2018). [Spatial aggregation methods for investigating the MAUP effects in migration
   analysis](https://doi.org/10.1007/s12061-018-9274-6). Applied Spatial Analysis and Policy 11, 693–711. *Passages: indicators, equations 11 to 15; model, equation 1; aggregation.*
   Its equation 14 has the net migration rate as 100 × intensity × effectiveness; with both in percent it is their product
   divided by 100, as in [2].
2. Rees, P. and others (2017). [The impact of internal migration on population redistribution: an international
   comparison](https://doi.org/10.1002/psp.2036). Population, Space and Place 23, e2036. *Passages: equations 1 to 8 and 12.*
3. Stillwell, J., Daras, K., Bell, M. and Lomax, N. (2014). The IMAGE Studio: a tool for internal migration analysis and modelling.
   Applied Spatial Analysis and Policy 7(1), 5–23. *Not read; cited in [1].*
4. Bell, M. and others (2002). Cross-national comparison of internal migration: issues and measures. Journal of the Royal
   Statistical Society 165(3), 435–464. *Not read; cited in [1] and [2].*
5. Stillwell, J. (1983). SPAINT: a computer program for spatial interaction model calibration and analysis. Computer Manual 14,
   School of Geography, University of Leeds. *Not read; cited in [1].*
6. Daras, K. (2014). *IMAGE Studio 1.4.2 User Manual*. School of Geography, University of Leeds. *Read: data preparation, indicators, model,
   appendix B.*
7. Office for National Statistics (2023). [Origin and destination of migrants, ODMG01EW](https://www.nomisweb.co.uk/sources/census_2021_od),
   Census 2021. Open Government Licence. *Data and metadata read.*
8. Leicht, E. A. and Newman, M. E. J. (2008). [Community structure in directed networks](https://doi.org/10.1103/PhysRevLett.100.118703). Physical
   Review Letters 100, 118703. *Abstract read; the formula was read in a later survey that cites it.*
9. Farmer, C. J. Q. and Fotheringham, A. S. (2011). [Network-based functional regions](https://doi.org/10.1068/a44136). Environment and Planning A
   43(11), 2723–2741. *Abstract read only.*

### Zone design

1. Daras, K. (2005). *An information statistics approach to zone design in the geography of health outcomes and
   provision*. PhD thesis, University of Newcastle, chapters 4, 6 and 8. *Passages.*
2. [Zobrist hashing](https://en.wikipedia.org/wiki/Zobrist_hashing), Wikipedia. *Summary.*
3. Woodruff, D. L. and Zemel, E. (1993). [Hashing vectors for tabu search](https://link.springer.com/doi/10.1007/BF02022565).
   Annals of Operations Research. *Abstract.*
4. Simon, F., Tittmann, P. and Trinks, M. (2011). [Counting connected set partitions of graphs](https://arxiv.org/abs/1005.1726).
   Electronic Journal of Combinatorics 18(1), P14. *Passages.* The hardness proof is for a more detailed count,
   by zones and inner borders together.
5. [OEIS A145835](https://oeis.org/A145835), number of compositions of the n × n grid graph. *Read, and reproduced up to 5 × 5.*
6. Keane, M. (1975). [The size of the region-building problem](https://ideas.repec.org/a/sae/envira/v7y1975i5p575-577.html).
   Environment and Planning A 7(5), 575–577. *Abstract.*
7. Najt, E., DeFord, D. and Solomon, J. (2019). [Complexity and geometry of sampling connected graph partitions](https://arxiv.org/abs/1908.08881).
   arXiv:1908.08881. *Passages.*
8. Kawahara, J., Horiyama, T., Hotta, K. and Minato, S. (2017).
   [Generating all patterns of graph partitions within a disparity bound](https://rd.springer.com/chapter/10.1007/978-3-319-53925-6_10).
   WALCOM 2017, LNCS 10167, 119–131. *Abstract.*
9. Fifield, B., Imai, K., Kawahara, J. and Kenny, C. T. (2020).
   [The essential role of empirical validation in legislative redistricting simulation](https://arxiv.org/abs/2006.10148).
   Statistics and Public Policy. *Passages.*
10. Akitaya, H. A. and others (2019). [Reconfiguration of connected graph partitions](https://arxiv.org/abs/1902.10765).
    arXiv:1902.10765, Theorem 5. *Passages.*
11. Akitaya, H. A. and others (2022). [Reconfiguration of connected graph partitions via recombination](https://arxiv.org/abs/2011.07378).
    Theoretical Computer Science 923. Theorems 3 and 10. *Passages.*
12. Duque, J. C., Church, R. L. and Middleton, R. S. (2011).
    [The p-regions problem](https://laro.lanl.gov/esploro/outputs/journalArticle/The-p-Regions-Problem/9916364371403761). *Abstract.*
13. Faber, D., Haunert, J.-H. and Mutzel, P. (2026).
    [Strong ILP formulations for the p-regions problem](https://arxiv.org/abs/2607.04886). ESA 2026. *Passages.*
14. Herrmann, S., Ochoa, G. and Rothlauf, F. (2016).
    [Coarse-grained barrier trees of fitness landscapes](https://www.cs.stir.ac.uk/~goc/papers/BarrierTreesPPSN2016.pdf). PPSN 2016. *Abstract.*
15. Duchin, M., Needham, T. and Weighill, T. (2020).
    [The (homological) persistence of gerrymandering](https://arxiv.org/abs/2007.02390). *Abstract.*
16. Brous and Shmoys (2025).
    [Optimizing districting plans to maximize majority-minority districts via IPs and local search](https://arxiv.org/abs/2508.07446). *Abstract.*
17. Openshaw, S. and Taylor, P. J. (1979). A million or so correlation coefficients: three experiments on the modifiable
    areal unit problem. In Wrigley, N. (ed.), *Statistical Applications in the Spatial Sciences*, Pion, London, 127–144.
    *Not read: known from papers that cite it, such as [Stillwell and others (2018)](https://eprints.whiterose.ac.uk/id/eprint/142470/7/Stillwell2018_Article_SpatialAggregationMethodsForIn.pdf).*
18. Donner, A. and Koval, J. J. (1980). The estimation of intraclass correlation in the analysis of family data.
    Biometrics 36, 19–25. *Not read. Said to be the source for groups of unequal size; the formula used here follows from the
    one-way analysis of variance and was checked against its variance components.*
19. Robinson, A. H. (1956). [The necessity of weighting values in correlation analysis of areal data](https://scilit.com/publications/5974b54f7057dd1cb8c238a128b8f585).
    Annals of the Association of American Geographers 46(2), 233–236. *Not read: only its record. Thought to weight by area of land, not by population as here.*
20. Fred, A. L. N. and Jain, A. K. (2005). Combining multiple clusterings using evidence accumulation. IEEE Transactions on
    Pattern Analysis and Machine Intelligence 27(6), 835–850. *Not read: known from papers that use it, such as [this one](https://arxiv.org/abs/2311.09272).*
21. DeFord, D., Duchin, M. and Solomon, J. (2019). [Recombination: a family of Markov chains for redistricting](https://arxiv.org/abs/1911.05725). *Abstract.*
22. Dinur, I. and Nissim, K. (2003). [Revealing information while preserving privacy](https://doi.org/10.1145/773153.773173).
    PODS 2003, 202–210. Why many exact results can give away the data behind them; used for lite copies of projects. *Abstract.*
