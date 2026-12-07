//! Resolve the search text to a place chosen by the user. Population breaks ties
//! between administrative matches; coordinates distinguish towns with the same name.
use super::{network, Position};
use serde_json::Value;
use std::cmp::Reverse;

fn chinese(text: &str) -> bool {
    text.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}
fn short_name(text: &str) -> &str {
    if !chinese(text) {
        return text;
    }
    text.strip_suffix(['省', '市', '区', '县'])
        .filter(|s| s.chars().nth(1).is_some())
        .unwrap_or(text)
}
fn seat(text: &str) -> Option<&'static str> {
    let endings = [
        "特别行政区",
        "维吾尔自治区",
        "壮族自治区",
        "回族自治区",
        "自治区",
        "省",
        "市",
    ];
    let name = endings
        .into_iter()
        .find_map(|suffix| text.strip_suffix(suffix))
        .unwrap_or(text);
    Some(match name {
        "内蒙古" => "呼和浩特",
        "宁夏" => "银川",
        "广西" => "南宁",
        "新疆" => "乌鲁木齐",
        "西藏" => "拉萨",
        "黑龙江" => "哈尔滨",
        "吉林" => "长春",
        "辽宁" => "沈阳",
        "河北" => "石家庄",
        "山西" => "太原",
        "山东" => "济南",
        "河南" => "郑州",
        "陕西" => "西安",
        "甘肃" => "兰州",
        "青海" => "西宁",
        "江苏" => "南京",
        "浙江" => "杭州",
        "安徽" => "合肥",
        "福建" => "福州",
        "江西" => "南昌",
        "湖北" => "武汉",
        "湖南" => "长沙",
        "广东" => "广州",
        "海南" => "海口",
        "四川" => "成都",
        "贵州" => "贵阳",
        "云南" => "昆明",
        "台湾" => "台北",
        _ => return None,
    })
}
pub(super) fn city_queries(text: &str) -> Vec<String> {
    let mut queries = Vec::with_capacity(3);
    let full = short_name(text);
    if chinese(text) && text.chars().nth(1).is_some() {
        if full == text && !text.ends_with('州') {
            queries.push(format!("{text}市"));
        }
        queries.push(text.to_owned());
        if let Some(capital) = seat(text).filter(|&s| s != full) {
            queries.push(capital.to_owned());
        }
        if full != text {
            queries.push(full.to_owned());
        }
    } else {
        queries.push(text.to_owned());
    }
    queries
}
pub(super) fn city_candidates(response: &Value) -> Vec<(Position, u64)> {
    let Some(items) = response["results"].as_array() else {
        return vec![];
    };
    let mut choices = Vec::with_capacity(items.len());
    for item in items {
        let feature = item["feature_code"].as_str().unwrap_or_default();
        if ["AIR", "RSTN", "BUS", "PRT", "HTL", "SCH", "HSP"]
            .into_iter()
            .any(|s| feature.starts_with(s))
        {
            continue;
        }
        let (Some(label), Some(lat), Some(lon)) = (
            item["name"].as_str(),
            item["latitude"].as_f64(),
            item["longitude"].as_f64(),
        ) else {
            continue;
        };
        let label = label.trim();
        let mut region = Vec::with_capacity(3);
        for name in ["admin2", "admin1", "country"]
            .into_iter()
            .filter_map(|k| item[k].as_str())
            .map(str::trim)
        {
            if !name.is_empty() && name != label && !region.contains(&name) {
                region.push(name);
            }
        }
        let place = Position {
            lat,
            lon,
            label: label.into(),
            region: region.join(" · "),
        };
        if place.valid() {
            choices.push((place, item["population"].as_u64().unwrap_or_default()));
        }
    }
    choices
}
pub(super) fn rank_cities(query: &str, mut candidates: Vec<(Position, u64)>) -> Vec<Position> {
    let base = short_name(query);
    candidates.sort_by_key(|(p, n)| {
        (
            p.label != query && short_name(&p.label) != base,
            Reverse(*n),
        )
    });
    let mut output: Vec<Position> = Vec::with_capacity(candidates.len());
    for (p, _) in candidates {
        if output.iter().all(|older| {
            older.label != p.label
                || (p.lat - older.lat).abs() >= 0.05
                || (p.lon - older.lon).abs() >= 0.05
        }) {
            output.push(p);
        }
    }
    output
}
pub fn search_cities(agent: &ureq::Agent, text: &str) -> Result<Vec<Position>, String> {
    let name = text.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let mut choices = Vec::new();
    let mut failure = None;
    for query in city_queries(name) {
        let mut endpoint = url::Url::parse("https://geocoding-api.open-meteo.com/v1/search")
            .map_err(|_| "城市搜索地址无效")?;
        endpoint.query_pairs_mut().extend_pairs([
            ("name", query.as_str()),
            ("language", "zh"),
            ("count", "10"),
            ("format", "json"),
        ]);
        match network::get(agent, &endpoint, "城市搜索") {
            Ok(payload) => choices.extend(city_candidates(&payload)),
            Err(error) => failure = Some(error),
        }
    }
    if choices.is_empty() {
        if let Some(error) = failure {
            return Err(error);
        }
    }
    Ok(rank_cities(name, choices))
}
pub(super) fn unique_city(mut places: Vec<Position>, text: &str) -> Result<Position, String> {
    if places.len() > 1 {
        return Err(format!("「{text}」有多个同名地点，请在设置中选择具体地区"));
    }
    places
        .pop()
        .ok_or_else(|| format!("没找到「{text}」，请试试完整市名或英文名"))
}
pub fn geocode(agent: &ureq::Agent, text: &str) -> Result<Position, String> {
    unique_city(search_cities(agent, text)?, text)
}
