//! Legacy functions (`{ "stops": … }`, `{ "type": "identity" }`) written as the expressions MapLibre converts them to
//! (its `convertFunction`), then compiled as any expression: a function of the zoom, of a property, or of both.
//!
//! Without its own `type`, a function interpolates its stops where the property interpolates (a color, a width) and
//! steps between them elsewhere (a pattern's image), as MapLibre reads it.

use super::json::Json;

/// The expression a legacy function stands for; `interpolated`: whether its property interpolates
#[must_use]
pub fn converted(function: &Json, interpolated: bool) -> Json {
    let Some(stops) = function.get("stops").and_then(Json::as_array) else {
        return identity(function);
    };
    let stops: Vec<(&Json, Json)> = stops
        .iter()
        .filter_map(|s| match s.as_array()?.as_slice() {
            [input, output, ..] => Some((input, literal(output))),
            _ => None,
        })
        .collect();
    let property = function.get("property");
    let by_zoom_and_property = stops.first().is_some_and(|(input, _)| input.is_object());

    if by_zoom_and_property {
        zoom_and_property(function, &stops, interpolated)
    } else if let Some(property) = property {
        let stops: Vec<(Json, Json)> = stops.into_iter().map(|(i, o)| (i.clone(), o)).collect();

        of_property(function, property, &stops, interpolated)
    } else {
        let stops: Vec<(Json, Json)> = stops.into_iter().map(|(i, o)| (i.clone(), o)).collect();

        of_input(function, Json::Array(vec![text("zoom")]), &stops, interpolated)
    }
}

fn text(s: &str) -> Json {
    Json::String(s.to_owned())
}

/// A list or an object as a literal (`["literal", …]`), anything else as it is
fn literal(value: &Json) -> Json {
    if value.is_array() || value.is_object() {
        Json::Array(vec![text("literal"), value.clone()])
    } else {
        value.clone()
    }
}

/// Its `type`, or by its property: `exponential` where it interpolates, `interval` elsewhere
fn kind(function: &Json, interpolated: bool) -> &str {
    function
        .get("type")
        .and_then(Json::as_str)
        .unwrap_or(if interpolated { "exponential" } else { "interval" })
}

/// The interpolation of its colors' space (`colorSpace`)
fn interpolate_operator(function: &Json) -> Json {
    text(match function.get("colorSpace").and_then(Json::as_str) {
        Some("hcl") => "interpolate-hcl",
        Some("lab") => "interpolate-lab",
        _ => "interpolate",
    })
}

/// `["linear"]`, or `["exponential", base]`
fn curve(function: &Json) -> Json {
    match function.get("base").and_then(Json::as_f64) {
        Some(base) if (base - 1.0).abs() > 0.0 => Json::Array(vec![text("exponential"), Json::Number(base)]),
        _ => Json::Array(vec![text("linear")]),
    }
}

/// A stop added to a curve (a step's first input left out), the same input twice kept once
fn push_stop(curve: &mut Vec<Json>, (input, output): (Json, Json), step: bool) {
    if curve.len() > 3 && curve.get(curve.len() - 2) == Some(&input) {
        return;
    }
    if !(step && curve.len() == 2) {
        curve.push(input);
    }
    curve.push(output);
}

/// A step of one stop: from 0 on, as MapLibre completes it
fn completed(mut curve: Vec<Json>) -> Json {
    if curve.first() == Some(&text("step")) && curve.len() == 3 {
        let output = curve[2].clone();

        curve.push(Json::Number(0.0));
        curve.push(output);
    }

    Json::Array(curve)
}

/// A function of `input` (the zoom): a step or an interpolation of its stops
fn of_input(function: &Json, input: Json, stops: &[(Json, Json)], interpolated: bool) -> Json {
    let step = kind(function, interpolated) == "interval";
    let mut curve = if step {
        vec![text("step"), input]
    } else {
        vec![interpolate_operator(function), self::curve(function), input]
    };

    for stop in stops {
        push_stop(&mut curve, stop.clone(), step);
    }

    completed(curve)
}

/// A function of a property: its value matched (categorical), stepped or interpolated (a number), its default where
/// it has none
fn of_property(function: &Json, property: &Json, stops: &[(Json, Json)], interpolated: bool) -> Json {
    let get = Json::Array(vec![text("get"), property.clone()]);
    let default = function.get("default").map(literal);
    let fallback = default.clone().unwrap_or(Json::Null);
    let numeric = || Json::Array(vec![text("number"), get.clone()]);

    let expression = match kind(function, interpolated) {
        "categorical" if matches!(stops.first(), Some((Json::Bool(_), _))) => {
            let mut case = vec![text("case")];

            for (input, output) in stops {
                case.push(Json::Array(vec![text("=="), get.clone(), input.clone()]));
                case.push(output.clone());
            }
            case.push(fallback);

            return Json::Array(case);
        }
        "categorical" => {
            let mut matched = vec![text("match"), get.clone()];

            for stop in stops {
                push_stop(&mut matched, stop.clone(), false);
            }
            matched.push(fallback);

            return Json::Array(matched);
        }
        "interval" => {
            let mut step = vec![text("step"), numeric()];

            for stop in stops {
                push_stop(&mut step, stop.clone(), true);
            }

            completed(step)
        }
        _ => {
            let mut curve = vec![interpolate_operator(function), self::curve(function), numeric()];

            for stop in stops {
                push_stop(&mut curve, stop.clone(), false);
            }

            Json::Array(curve)
        }
    };

    // Its default where the property is not a number
    match default {
        Some(default) => Json::Array(vec![
            text("case"),
            Json::Array(vec![text("=="), Json::Array(vec![text("typeof"), get]), text("number")]),
            expression,
            default,
        ]),
        None => expression,
    }
}

/// A function of the zoom and of a property: per zoom of its stops, the function of the property at that zoom, those
/// interpolated or stepped by zoom
fn zoom_and_property(function: &Json, stops: &[(&Json, Json)], interpolated: bool) -> Json {
    let property = function.get("property").cloned().unwrap_or(Json::Null);
    let mut zooms: Vec<(Json, Vec<(Json, Json)>)> = Vec::new();

    for (input, output) in stops {
        let zoom = input.get("zoom").cloned().unwrap_or(Json::Null);
        let value = input.get("value").cloned().unwrap_or(Json::Null);

        match zooms.iter_mut().find(|(z, _)| *z == zoom) {
            Some((_, of_zoom)) => of_zoom.push((value, output.clone())),
            None => zooms.push((zoom, vec![(value, output.clone())])),
        }
    }

    // The base is the zoom's: the property is read linearly between two stops
    // (<https://github.com/maplibre/maplibre-style-spec/blob/v23.0.0/src/function/index.ts>, `featureFunctions`)
    let of_zoom_stop = match function {
        Json::Object(entries) => Json::Object(entries.iter().filter(|(key, _)| key != "base").cloned().collect()),
        _ => function.clone(),
    };
    let step = !interpolated;
    let mut curve = if step {
        vec![text("step"), Json::Array(vec![text("zoom")])]
    } else {
        vec![
            interpolate_operator(function),
            self::curve(function),
            Json::Array(vec![text("zoom")]),
        ]
    };

    for (zoom, of_zoom) in zooms {
        push_stop(
            &mut curve,
            (zoom, of_property(&of_zoom_stop, &property, &of_zoom, interpolated)),
            step,
        );
    }

    completed(curve)
}

/// An identity function: its property as it is, its default where it has none
fn identity(function: &Json) -> Json {
    let get = Json::Array(vec![
        text("get"),
        function.get("property").cloned().unwrap_or(Json::Null),
    ]);

    match function.get("default") {
        Some(default) => Json::Array(vec![text("coalesce"), get, literal(default)]),
        None => get,
    }
}
