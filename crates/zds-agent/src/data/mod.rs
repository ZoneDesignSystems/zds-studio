//! Finding public data for the United Kingdom, and getting them once the
//! person has agreed. Questions about what there is go to the services freely;
//! the data themselves are asked for only by [`offer`].

mod nomis;
mod offer;
mod ons;
mod web;

pub use nomis::{Categories, categories};
pub(crate) use offer::variables;
pub use offer::{Desk, Item, Offer, Picked};

use crate::{Tool, tools::tool};

/// Tools that look for data. They need a person at a [`Desk`].
pub(crate) fn tools() -> Vec<Tool> {
    vec![
        tool("find_variables", "Look for variables", true,
            "Searches the datasets of Nomis (Office for National Statistics) for variables about areas of the UK, such as population, health, work, housing or benefits. Common ones need no search: NM_2002_1 population of districts, every year; NM_2014_1 population of small areas (LSOA, MSOA), every year; from the Census 2021: NM_2055_1 general health, NM_2056_1 disability, NM_2083_1 economic activity, NM_2031_1 deprived households.",
            nomis::find_variables),
        tool("show_census_variables", "List census variables", true,
            "Shows the person a list of all topics of the Census 2021 (England and Wales) with their categories, to look through and tick. Use it when they ask what there is, or want to choose themselves.",
            nomis::show_census),
        tool("describe_variables", "Look at a dataset", true,
            "Shows what one Nomis dataset offers: years, sizes of areas, and the categories to choose from. Use it before offer_data.",
            nomis::describe_variables),
        tool("offer_data", "Get data", false,
            "Gets data for a new project. Shows the person which boundaries, variables and, if asked for, moves will be downloaded, and waits for their decision. Boundaries that fit the codes of the variables are found by itself. If they agree, it downloads the files and makes a project with everything in it. Needs at least one variable.",
            offer::offer_data),
        tool("offer_more", "Get more data", false,
            "Adds variables, or moves of people, to a project that is there already, such as the one that is open. The data are matched by the official codes of its areas (GSS codes such as E01011264), of any place in the UK that the dataset covers. Shows the person what will be downloaded and waits for their decision.",
            offer::offer_more),
    ]
}
