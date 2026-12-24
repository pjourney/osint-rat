//! Geospatial & Infrastructure Map Studio analytics.
//!
//! Pure, deterministic views over a TLP-redacted [`InvestigationData`] snapshot.
//! Never touches SQLite, never fetches map tiles, and never panics on untrusted
//! coordinates. Callers must apply bi-temporal `as_of` and marking-ceiling
//! redaction before invoking [`build_geo_studio`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::assertion::PropertyAssertion;
use super::common::{Confidence, Provenance};
use super::entity::{Entity, EntityKind};
use super::event::Event;
use super::geo::{
    GeoJsonCoordinates, GeoJsonFeature, GeoJsonFeatureCollection, GeoJsonGeometry, GeoPoint,
    GeoRecordKind, haversine_km, normalize_country, point_from_fields,
};
use super::marking::Marking;
use super::relationship::Relationship;
use super::temporal::TemporalQuery;
use super::workspace::InvestigationData;

/// Property keys that can place a pin or feed infrastructure rollups.
const GEO_STUDIO_FIELD_KEYS: &[&str] = &[
    "lat",
    "lon",
    "latitude",
    "longitude",
    "geo_lat",
    "geo_lon",
    "coordinates",
    "coords",
    "geo",
    "latlon",
    "country",
    "city",
    "asn",
    "as",
    "prefix",
    "cidr",
    "ip",
    "marking",
    "confidence",
];

/// Default co-location radius in kilometres.
pub const DEFAULT_GEO_STUDIO_RADIUS_KM: f64 = 50.0;
/// Inclusive lower bound for `radius_km`.
pub const MIN_GEO_STUDIO_RADIUS_KM: f64 = 1.0;
/// Inclusive upper bound for `radius_km`.
pub const MAX_GEO_STUDIO_RADIUS_KM: f64 = 2000.0;

/// Invalid studio query (non-finite or out-of-range radius).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeoStudioError {
    pub message: String,
}

impl GeoStudioError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for GeoStudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for GeoStudioError {}

/// Parses `radius_km`. Missing values default to [`DEFAULT_GEO_STUDIO_RADIUS_KM`].
pub fn parse_geo_studio_radius_km(raw: Option<&str>) -> Result<f64, GeoStudioError> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(DEFAULT_GEO_STUDIO_RADIUS_KM);
    };
    let parsed: f64 = raw.parse().map_err(|_| {
        GeoStudioError::new(format!(
            "radius_km must be a finite number in [{MIN_GEO_STUDIO_RADIUS_KM}, {MAX_GEO_STUDIO_RADIUS_KM}]"
        ))
    })?;
    validate_geo_studio_radius_km(parsed)
}

/// Validates a finite radius inside the inclusive studio bounds.
pub fn validate_geo_studio_radius_km(radius_km: f64) -> Result<f64, GeoStudioError> {
    if !radius_km.is_finite()
        || !(MIN_GEO_STUDIO_RADIUS_KM..=MAX_GEO_STUDIO_RADIUS_KM).contains(&radius_km)
    {
        return Err(GeoStudioError::new(format!(
            "radius_km must be a finite number in [{MIN_GEO_STUDIO_RADIUS_KM}, {MAX_GEO_STUDIO_RADIUS_KM}]"
        )));
    }
    Ok(radius_km)
}

/// One mapped entity or event pin for the studio map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoStudioPoint {
    pub id: Uuid,
    pub record_kind: GeoRecordKind,
    pub entity_type: String,
    pub label: String,
    pub short_ref: String,
    pub lat: f64,
    pub lon: f64,
    pub provenance: Provenance,
    pub marking: Marking,
    pub confidence: Confidence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cidr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
}

/// Deterministic single-linkage proximity cluster.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoStudioCluster {
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    pub member_ids: Vec<Uuid>,
    pub member_count: usize,
    pub max_spread_km: f64,
    pub shared_countries: Vec<String>,
    pub shared_asns: Vec<String>,
}

/// Relationship arc between two mapped points. Always TLP-filtered by the caller snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoStudioArc {
    pub relationship_id: Uuid,
    pub kind: String,
    pub directed: bool,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub from_lat: f64,
    pub from_lon: f64,
    pub to_lat: f64,
    pub to_lon: f64,
    pub distance_km: f64,
    pub provenance: Provenance,
    pub marking: Marking,
}

/// Country / ASN / CIDR infrastructure summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoStudioRollup {
    pub key: String,
    pub entity_count: usize,
    pub mapped_count: usize,
    pub unmapped_count: usize,
    pub tlp_distribution: BTreeMap<String, usize>,
}

/// Full studio payload for `GET …/geo/studio`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GeoStudioView {
    pub radius_km: f64,
    pub points: Vec<GeoStudioPoint>,
    pub clusters: Vec<GeoStudioCluster>,
    pub arcs: Vec<GeoStudioArc>,
    pub countries: Vec<GeoStudioRollup>,
    pub asns: Vec<GeoStudioRollup>,
    pub cidrs: Vec<GeoStudioRollup>,
    pub mapped_entities: usize,
    pub mapped_events: usize,
    pub unmapped_entities: usize,
    pub total_entities: usize,
    pub geojson: GeoJsonFeatureCollection,
}

/// Rewrites geo-bearing fields from the as-of assertion snapshot.
///
/// [`snapshot_as_of`] filters assertions and relationships but leaves
/// [`Entity::fields`] as the current projection. Without this rewrite, a
/// `known_at` / validity slice would still leak later coordinates, countries,
/// ASNs, and IP prefixes from those cached fields.
pub fn materialize_geo_studio_as_of(
    original: &InvestigationData,
    snapshot: &mut InvestigationData,
    query: TemporalQuery,
) {
    let asserted_keys = asserted_geo_keys(original);
    for entity in &mut snapshot.entities {
        materialize_entity_geo_fields(entity, &snapshot.property_assertions, &asserted_keys, query);
    }
    if let Some(known_at) = query.known_at {
        snapshot
            .entities
            .retain(|entity| entity.created_at <= known_at);
        let kept: BTreeSet<Uuid> = snapshot.entities.iter().map(|entity| entity.id).collect();
        snapshot.events.retain(|event| {
            event.created_at <= known_at
                && event.started_at <= query.valid_at
                && event.entity_ids.iter().all(|id| kept.contains(id))
        });
        snapshot.relationships.retain(|relationship| {
            kept.contains(&relationship.from_id) && kept.contains(&relationship.to_id)
        });
        snapshot
            .property_assertions
            .retain(|assertion| kept.contains(&assertion.entity_id));
    } else {
        snapshot
            .events
            .retain(|event| event.started_at <= query.valid_at);
    }
}

fn asserted_geo_keys(original: &InvestigationData) -> BTreeSet<(Uuid, String)> {
    original
        .property_assertions
        .iter()
        .filter(|assertion| GEO_STUDIO_FIELD_KEYS.contains(&assertion.key.as_str()))
        .map(|assertion| (assertion.entity_id, assertion.key.clone()))
        .collect()
}

fn materialize_entity_geo_fields(
    entity: &mut Entity,
    assertions: &[PropertyAssertion],
    asserted_keys: &BTreeSet<(Uuid, String)>,
    query: TemporalQuery,
) {
    for key in GEO_STUDIO_FIELD_KEYS {
        if !asserted_keys.contains(&(entity.id, (*key).to_string())) {
            continue;
        }
        match as_of_assertion_value(assertions, entity.id, key, query) {
            Some(value) => entity.fields.set(*key, value),
            None => {
                entity.fields.remove(key);
            }
        }
    }
}

fn as_of_assertion_value(
    assertions: &[PropertyAssertion],
    entity_id: Uuid,
    key: &str,
    query: TemporalQuery,
) -> Option<String> {
    let mut chosen: Option<&PropertyAssertion> = None;
    for assertion in assertions {
        if assertion.entity_id != entity_id || assertion.key != key {
            continue;
        }
        if query.known_at.is_none() && !assertion.is_active() {
            continue;
        }
        let take = match chosen {
            None => true,
            Some(current) => {
                assertion.asserted_at > current.asserted_at
                    || (assertion.asserted_at == current.asserted_at && assertion.id > current.id)
            }
        };
        if take {
            chosen = Some(assertion);
        }
    }
    chosen.map(|assertion| assertion.value.clone())
}

/// Builds the studio view from an already as-of / TLP-redacted snapshot.
pub fn build_geo_studio(data: &InvestigationData, radius_km: f64) -> GeoStudioView {
    let radius_km = if radius_km.is_finite()
        && (MIN_GEO_STUDIO_RADIUS_KM..=MAX_GEO_STUDIO_RADIUS_KM).contains(&radius_km)
    {
        radius_km
    } else {
        DEFAULT_GEO_STUDIO_RADIUS_KM
    };

    let mut points: Vec<GeoStudioPoint> = Vec::new();
    let mut point_index: HashMap<Uuid, GeoPoint> = HashMap::new();
    let mut mapped_entity_ids: BTreeSet<Uuid> = BTreeSet::new();
    let mut total_entities: usize = 0;
    let mut unmapped_entities: usize = 0;

    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        total_entities += 1;
        if let Some(point) = point_from_fields(&entity.fields) {
            mapped_entity_ids.insert(entity.id);
            point_index.insert(entity.id, point);
            points.push(point_from_entity(entity, point));
        } else {
            unmapped_entities += 1;
        }
    }

    let mut mapped_events: usize = 0;
    for event in &data.events {
        if let Some(point) = point_from_fields(&event.fields) {
            mapped_events += 1;
            point_index.insert(event.id, point);
            points.push(point_from_event(event, point));
        }
    }

    points.sort_by(|left, right| {
        left.id
            .cmp(&right.id)
            .then_with(|| left.record_kind.cmp(&right.record_kind))
            .then_with(|| left.label.cmp(&right.label))
    });

    let clusters = cluster_points(&points, radius_km);
    let arcs = build_arcs(data, &point_index);
    let countries = rollup_entities(data, &mapped_entity_ids, RollupAxis::Country);
    let asns = rollup_entities(data, &mapped_entity_ids, RollupAxis::Asn);
    let cidrs = rollup_entities(data, &mapped_entity_ids, RollupAxis::Cidr);
    let geojson = build_studio_geojson(&points, &arcs, &clusters);

    GeoStudioView {
        radius_km,
        mapped_entities: mapped_entity_ids.len(),
        mapped_events,
        unmapped_entities,
        total_entities,
        points,
        clusters,
        arcs,
        countries,
        asns,
        cidrs,
        geojson,
    }
}

fn point_from_entity(entity: &Entity, point: GeoPoint) -> GeoStudioPoint {
    GeoStudioPoint {
        id: entity.id,
        record_kind: GeoRecordKind::Entity,
        entity_type: entity.kind.as_str().to_string(),
        label: entity.display_name().to_string(),
        short_ref: entity.short_ref().to_string(),
        lat: point.lat(),
        lon: point.lon(),
        provenance: entity.provenance,
        marking: entity.marking(),
        confidence: confidence_from_fields(entity),
        country: country_of_entity(entity),
        city: optional_field(entity, "city"),
        asn: asn_of_entity(entity),
        cidr: cidr_of_entity(entity),
        ip: ip_of_entity(entity),
    }
}

fn point_from_event(event: &Event, point: GeoPoint) -> GeoStudioPoint {
    GeoStudioPoint {
        id: event.id,
        record_kind: GeoRecordKind::Event,
        entity_type: event.kind.as_str().to_string(),
        label: event.title.clone(),
        short_ref: event.short_ref().to_string(),
        lat: point.lat(),
        lon: point.lon(),
        provenance: event.provenance,
        marking: Marking::Unmarked,
        confidence: Confidence::Unknown,
        country: event.fields.get("country").and_then(normalize_country),
        city: event
            .fields
            .get("city")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
        asn: event
            .fields
            .get("asn")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
        cidr: event
            .fields
            .get("prefix")
            .or_else(|| event.fields.get("cidr"))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
        ip: event
            .fields
            .get("ip")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
    }
}

fn confidence_from_fields(entity: &Entity) -> Confidence {
    entity
        .fields
        .get("confidence")
        .and_then(Confidence::parse)
        .unwrap_or(Confidence::Unknown)
}

fn optional_field(entity: &Entity, key: &str) -> Option<String> {
    entity
        .fields
        .get(key)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn country_of_entity(entity: &Entity) -> Option<String> {
    entity.fields.get("country").and_then(normalize_country)
}

fn asn_of_entity(entity: &Entity) -> Option<String> {
    if entity.kind == EntityKind::Asn {
        let value = entity.value.trim();
        if !value.is_empty() {
            return Some(canonicalize_asn(value));
        }
    }
    optional_field(entity, "asn")
        .or_else(|| optional_field(entity, "as"))
        .map(|value| canonicalize_asn(&value))
}

fn canonicalize_asn(raw: &str) -> String {
    let trimmed = raw.trim();
    let digits = trimmed
        .strip_prefix("AS")
        .or_else(|| trimmed.strip_prefix("as"))
        .unwrap_or(trimmed);
    if digits.bytes().all(|byte| byte.is_ascii_digit()) && !digits.is_empty() {
        format!("AS{digits}")
    } else {
        trimmed.to_ascii_uppercase()
    }
}

fn cidr_of_entity(entity: &Entity) -> Option<String> {
    if let Some(prefix) =
        optional_field(entity, "prefix").or_else(|| optional_field(entity, "cidr"))
    {
        return Some(prefix);
    }
    ip_of_entity(entity).and_then(|ip| host_prefix(&ip))
}

fn ip_of_entity(entity: &Entity) -> Option<String> {
    if entity.kind == EntityKind::Ip {
        let value = entity.value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    optional_field(entity, "ip")
}

fn host_prefix(ip: &str) -> Option<String> {
    match ip.parse::<IpAddr>() {
        Ok(IpAddr::V4(addr)) => Some(format!("{addr}/32")),
        Ok(IpAddr::V6(addr)) => Some(format!("{addr}/128")),
        Err(_) => None,
    }
}

fn cluster_points(points: &[GeoStudioPoint], radius_km: f64) -> Vec<GeoStudioCluster> {
    let count = points.len();
    if count == 0 {
        return Vec::new();
    }
    let mut parent: Vec<usize> = (0..count).collect();
    for left in 0..count {
        for right in (left + 1)..count {
            let Some(a) = geo_point_of(points, left) else {
                continue;
            };
            let Some(b) = geo_point_of(points, right) else {
                continue;
            };
            if haversine_km(a, b) <= radius_km {
                union_roots(&mut parent, left, right);
            }
        }
    }

    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..count {
        let root = find_root(&mut parent, index);
        groups.entry(root).or_default().push(index);
    }

    let mut clusters: Vec<GeoStudioCluster> = groups
        .into_values()
        .filter(|members| members.len() >= 2)
        .map(|members| cluster_from_members(points, &members))
        .collect();
    clusters.sort_by(|left, right| {
        right
            .member_count
            .cmp(&left.member_count)
            .then_with(|| left.id.cmp(&right.id))
    });
    clusters
}

fn geo_point_of(points: &[GeoStudioPoint], index: usize) -> Option<GeoPoint> {
    let point = points.get(index)?;
    GeoPoint::new(point.lat, point.lon)
}

fn find_root(parent: &mut [usize], index: usize) -> usize {
    let mut current = index;
    loop {
        let Some(&next) = parent.get(current) else {
            return current;
        };
        if next == current {
            return current;
        }
        let Some(&grand) = parent.get(next) else {
            return next;
        };
        if let Some(slot) = parent.get_mut(current) {
            *slot = grand;
        }
        current = next;
    }
}

fn union_roots(parent: &mut [usize], left: usize, right: usize) {
    let root_left = find_root(parent, left);
    let root_right = find_root(parent, right);
    if root_left == root_right {
        return;
    }
    let (keep, absorb) = if root_left < root_right {
        (root_left, root_right)
    } else {
        (root_right, root_left)
    };
    if let Some(slot) = parent.get_mut(absorb) {
        *slot = keep;
    }
}

fn cluster_from_members(points: &[GeoStudioPoint], members: &[usize]) -> GeoStudioCluster {
    let mut member_ids: Vec<Uuid> = members
        .iter()
        .filter_map(|index| points.get(*index).map(|point| point.id))
        .collect();
    member_ids.sort();
    let id = cluster_id(&member_ids);
    let (lat, lon) = centroid(points, members);
    let max_spread_km = max_spread(points, members);
    let shared_countries = shared_tags(points, members, |point| point.country.clone());
    let shared_asns = shared_tags(points, members, |point| point.asn.clone());
    GeoStudioCluster {
        id,
        lat,
        lon,
        member_count: member_ids.len(),
        member_ids,
        max_spread_km,
        shared_countries,
        shared_asns,
    }
}

fn cluster_id(member_ids: &[Uuid]) -> String {
    let joined = member_ids
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(":");
    format!("cluster:{joined}")
}

fn centroid(points: &[GeoStudioPoint], members: &[usize]) -> (f64, f64) {
    if members.is_empty() {
        return (0.0, 0.0);
    }
    let mut lat_sum = 0.0;
    let mut sin_sum = 0.0;
    let mut cos_sum = 0.0;
    let mut used = 0.0;
    for index in members {
        let Some(point) = points.get(*index) else {
            continue;
        };
        lat_sum += point.lat;
        let lon_rad = point.lon.to_radians();
        sin_sum += lon_rad.sin();
        cos_sum += lon_rad.cos();
        used += 1.0;
    }
    if used == 0.0 {
        return (0.0, 0.0);
    }
    let lat = round6(lat_sum / used);
    let lon = round6(sin_sum.atan2(cos_sum).to_degrees());
    (lat, lon)
}

fn max_spread(points: &[GeoStudioPoint], members: &[usize]) -> f64 {
    let mut max_km: f64 = 0.0;
    for (offset, left) in members.iter().enumerate() {
        for right in members.iter().skip(offset + 1) {
            let Some(a) = geo_point_of(points, *left) else {
                continue;
            };
            let Some(b) = geo_point_of(points, *right) else {
                continue;
            };
            let distance = haversine_km(a, b);
            if distance > max_km {
                max_km = distance;
            }
        }
    }
    max_km
}

fn shared_tags(
    points: &[GeoStudioPoint],
    members: &[usize],
    extract: impl Fn(&GeoStudioPoint) -> Option<String>,
) -> Vec<String> {
    let mut intersection: Option<BTreeSet<String>> = None;
    for index in members {
        let Some(point) = points.get(*index) else {
            continue;
        };
        let mut tags = BTreeSet::new();
        if let Some(value) = extract(point) {
            tags.insert(value);
        }
        intersection = Some(match intersection {
            None => tags,
            Some(current) => current.intersection(&tags).cloned().collect(),
        });
    }
    intersection.unwrap_or_default().into_iter().collect()
}

fn round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

fn build_arcs(
    data: &InvestigationData,
    point_index: &HashMap<Uuid, GeoPoint>,
) -> Vec<GeoStudioArc> {
    let mut arcs: Vec<GeoStudioArc> = data
        .relationships
        .iter()
        .filter_map(|relationship| arc_from_relationship(data, relationship, point_index))
        .collect();
    arcs.sort_by(|left, right| {
        left.relationship_id
            .cmp(&right.relationship_id)
            .then_with(|| left.from_id.cmp(&right.from_id))
            .then_with(|| left.to_id.cmp(&right.to_id))
    });
    arcs
}

fn arc_from_relationship(
    data: &InvestigationData,
    relationship: &Relationship,
    point_index: &HashMap<Uuid, GeoPoint>,
) -> Option<GeoStudioArc> {
    if data.is_absorbed(relationship.from_id) || data.is_absorbed(relationship.to_id) {
        return None;
    }
    let from = *point_index.get(&relationship.from_id)?;
    let to = *point_index.get(&relationship.to_id)?;
    let marking = relationship_marking(data, relationship);
    Some(GeoStudioArc {
        relationship_id: relationship.id,
        kind: relationship.kind.clone(),
        directed: true,
        from_id: relationship.from_id,
        to_id: relationship.to_id,
        from_lat: from.lat(),
        from_lon: from.lon(),
        to_lat: to.lat(),
        to_lon: to.lon(),
        distance_km: haversine_km(from, to),
        provenance: relationship.provenance,
        marking,
    })
}

fn relationship_marking(data: &InvestigationData, relationship: &Relationship) -> Marking {
    let from = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.from_id)
        .map(Entity::marking)
        .unwrap_or(Marking::Unmarked);
    let to = data
        .entities
        .iter()
        .find(|entity| entity.id == relationship.to_id)
        .map(Entity::marking)
        .unwrap_or(Marking::Unmarked);
    from.restrict(to)
}

#[derive(Clone, Copy)]
enum RollupAxis {
    Country,
    Asn,
    Cidr,
}

fn rollup_entities(
    data: &InvestigationData,
    mapped_ids: &BTreeSet<Uuid>,
    axis: RollupAxis,
) -> Vec<GeoStudioRollup> {
    let mut buckets: BTreeMap<String, GeoStudioRollup> = BTreeMap::new();
    for entity in &data.entities {
        if data.is_absorbed(entity.id) {
            continue;
        }
        let Some(key) = rollup_key(entity, axis) else {
            continue;
        };
        let entry = buckets
            .entry(key.clone())
            .or_insert_with(|| GeoStudioRollup {
                key,
                entity_count: 0,
                mapped_count: 0,
                unmapped_count: 0,
                tlp_distribution: BTreeMap::new(),
            });
        entry.entity_count += 1;
        if mapped_ids.contains(&entity.id) {
            entry.mapped_count += 1;
        } else {
            entry.unmapped_count += 1;
        }
        let marking = entity.marking().as_str().to_string();
        *entry.tlp_distribution.entry(marking).or_insert(0) += 1;
    }
    let mut rows: Vec<GeoStudioRollup> = buckets.into_values().collect();
    rows.sort_by(|left, right| {
        right
            .entity_count
            .cmp(&left.entity_count)
            .then_with(|| left.key.cmp(&right.key))
    });
    rows
}

fn rollup_key(entity: &Entity, axis: RollupAxis) -> Option<String> {
    match axis {
        RollupAxis::Country => country_of_entity(entity),
        RollupAxis::Asn => asn_of_entity(entity),
        RollupAxis::Cidr => cidr_of_entity(entity),
    }
}

fn build_studio_geojson(
    points: &[GeoStudioPoint],
    arcs: &[GeoStudioArc],
    clusters: &[GeoStudioCluster],
) -> GeoJsonFeatureCollection {
    let mut features = Vec::new();
    for point in points {
        features.push(point_feature(point));
    }
    for cluster in clusters {
        features.push(cluster_feature(cluster));
    }
    for arc in arcs {
        features.push(arc_feature(arc));
    }
    GeoJsonFeatureCollection {
        feature_type: "FeatureCollection",
        features,
    }
}

fn point_feature(point: &GeoStudioPoint) -> GeoJsonFeature {
    let mut properties = serde_json::Map::new();
    properties.insert("feature_role".into(), "mapped_point".into());
    properties.insert("record_kind".into(), point.record_kind.as_str().into());
    properties.insert("entity_type".into(), point.entity_type.clone().into());
    properties.insert("label".into(), point.label.clone().into());
    properties.insert("short_ref".into(), point.short_ref.clone().into());
    properties.insert("provenance".into(), point.provenance.as_str().into());
    properties.insert("marking".into(), point.marking.as_str().into());
    properties.insert("confidence".into(), point.confidence.as_str().into());
    insert_opt(&mut properties, "country", point.country.as_deref());
    insert_opt(&mut properties, "city", point.city.as_deref());
    insert_opt(&mut properties, "asn", point.asn.as_deref());
    insert_opt(&mut properties, "cidr", point.cidr.as_deref());
    insert_opt(&mut properties, "ip", point.ip.as_deref());
    GeoJsonFeature {
        feature_type: "Feature",
        id: point.id.to_string(),
        geometry: Some(GeoJsonGeometry {
            geometry_type: "Point",
            coordinates: GeoJsonCoordinates::Point([point.lon, point.lat]),
        }),
        properties,
    }
}

fn cluster_feature(cluster: &GeoStudioCluster) -> GeoJsonFeature {
    let mut properties = serde_json::Map::new();
    properties.insert("feature_role".into(), "proximity_cluster".into());
    properties.insert("member_count".into(), cluster.member_count.into());
    properties.insert("max_spread_km".into(), cluster.max_spread_km.into());
    properties.insert(
        "member_ids".into(),
        cluster
            .member_ids
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(",")
            .into(),
    );
    GeoJsonFeature {
        feature_type: "Feature",
        id: cluster.id.clone(),
        geometry: Some(GeoJsonGeometry {
            geometry_type: "Point",
            coordinates: GeoJsonCoordinates::Point([cluster.lon, cluster.lat]),
        }),
        properties,
    }
}

fn arc_feature(arc: &GeoStudioArc) -> GeoJsonFeature {
    let mut properties = serde_json::Map::new();
    properties.insert("feature_role".into(), "relationship_arc".into());
    properties.insert("kind".into(), arc.kind.clone().into());
    properties.insert("directed".into(), arc.directed.into());
    properties.insert("from_id".into(), arc.from_id.to_string().into());
    properties.insert("to_id".into(), arc.to_id.to_string().into());
    properties.insert("distance_km".into(), arc.distance_km.into());
    properties.insert("provenance".into(), arc.provenance.as_str().into());
    properties.insert("marking".into(), arc.marking.as_str().into());
    GeoJsonFeature {
        feature_type: "Feature",
        id: arc.relationship_id.to_string(),
        geometry: Some(GeoJsonGeometry {
            geometry_type: "LineString",
            coordinates: GeoJsonCoordinates::LineString(vec![
                [arc.from_lon, arc.from_lat],
                [arc.to_lon, arc.to_lat],
            ]),
        }),
        properties,
    }
}

fn insert_opt(
    properties: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<&str>,
) {
    if let Some(value) = value {
        properties.insert(key.into(), value.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, Entity, EntityKind, Event, Fields, Investigation, InvestigationData,
        Provenance, Relationship, TimelineKind, now,
    };

    fn empty_data() -> InvestigationData {
        InvestigationData::empty(Investigation {
            id: Uuid::new_v4(),
            name: "geo-studio".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: now(),
            updated_at: now(),
        })
    }

    fn entity(
        investigation_id: Uuid,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
        annotate: impl FnOnce(&mut Fields),
    ) -> Entity {
        let mut fields = Fields::new();
        annotate(&mut fields);
        Entity {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance,
            fields,
            source_ids: Vec::new(),
            created_at: now(),
            updated_at: now(),
        }
    }

    #[test]
    fn parse_radius_defaults_and_rejects_out_of_range() {
        assert_eq!(
            parse_geo_studio_radius_km(None).expect("default"),
            DEFAULT_GEO_STUDIO_RADIUS_KM
        );
        assert_eq!(parse_geo_studio_radius_km(Some("50")).expect("50"), 50.0);
        assert!(parse_geo_studio_radius_km(Some("0.5")).is_err());
        assert!(parse_geo_studio_radius_km(Some("2000.1")).is_err());
        assert!(parse_geo_studio_radius_km(Some("NaN")).is_err());
        assert!(parse_geo_studio_radius_km(Some("inf")).is_err());
        assert!(parse_geo_studio_radius_km(Some("abc")).is_err());
        assert_eq!(parse_geo_studio_radius_km(Some("1")).expect("min"), 1.0);
        assert_eq!(
            parse_geo_studio_radius_km(Some("2000")).expect("max"),
            2000.0
        );
    }

    #[test]
    fn mapped_points_validate_coordinates_and_preserve_provenance() {
        let mut data = empty_data();
        let investigation_id = data.investigation.id;
        data.entities.push(entity(
            investigation_id,
            1,
            EntityKind::Ip,
            "192.0.2.10",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7128");
                fields.set("lon", "-74.0060");
                fields.set("country", "US");
                fields.set("city", "New York");
                fields.set("asn", "64500");
                fields.set("prefix", "192.0.2.0/24");
                fields.set("marking", "tlp:green");
                fields.set("confidence", "high");
            },
        ));
        data.entities.push(entity(
            investigation_id,
            2,
            EntityKind::Ip,
            "198.51.100.1",
            Provenance::Agent,
            |fields| {
                fields.set("lat", "91");
                fields.set("lon", "0");
            },
        ));
        let view = build_geo_studio(&data, 50.0);
        assert_eq!(view.points.len(), 1);
        let point = &view.points[0];
        assert_eq!(point.provenance, Provenance::Collected);
        assert_eq!(point.marking, Marking::TlpGreen);
        assert_eq!(point.confidence, Confidence::High);
        assert_eq!(point.country.as_deref(), Some("US"));
        assert_eq!(point.city.as_deref(), Some("New York"));
        assert_eq!(point.asn.as_deref(), Some("AS64500"));
        assert_eq!(point.cidr.as_deref(), Some("192.0.2.0/24"));
        assert_eq!(point.ip.as_deref(), Some("192.0.2.10"));
        assert_eq!(view.unmapped_entities, 1);
    }

    #[test]
    fn clustering_is_deterministic_single_linkage() {
        let mut data = empty_data();
        let investigation_id = data.investigation.id;
        let nyc_a = entity(
            investigation_id,
            1,
            EntityKind::Location,
            "nyc-a",
            Provenance::Analyst,
            |fields| {
                fields.set("lat", "40.7128");
                fields.set("lon", "-74.0060");
                fields.set("country", "US");
                fields.set("asn", "AS64500");
            },
        );
        let nyc_b = entity(
            investigation_id,
            2,
            EntityKind::Location,
            "nyc-b",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7580");
                fields.set("lon", "-73.9855");
                fields.set("country", "US");
                fields.set("asn", "AS64500");
            },
        );
        let london = entity(
            investigation_id,
            3,
            EntityKind::Location,
            "london",
            Provenance::External,
            |fields| {
                fields.set("lat", "51.5074");
                fields.set("lon", "-0.1278");
                fields.set("country", "GB");
            },
        );
        data.entities = vec![london, nyc_b, nyc_a];
        let first = build_geo_studio(&data, 50.0);
        let second = build_geo_studio(&data, 50.0);
        assert_eq!(first.clusters, second.clusters);
        assert_eq!(first.clusters.len(), 1);
        assert_eq!(first.clusters[0].member_count, 2);
        assert_eq!(first.clusters[0].shared_countries, vec!["US".to_string()]);
        assert_eq!(first.clusters[0].shared_asns, vec!["AS64500".to_string()]);
        assert!(first.clusters[0].max_spread_km < 50.0);
        let wide = build_geo_studio(&data, 2000.0);
        assert_eq!(wide.clusters.len(), 1);
        assert_eq!(wide.clusters[0].member_count, 2);
        let tight = build_geo_studio(&data, 1.0);
        assert!(tight.clusters.is_empty());
    }

    #[test]
    fn arcs_require_both_mapped_endpoints() {
        let mut data = empty_data();
        let investigation_id = data.investigation.id;
        let left = entity(
            investigation_id,
            1,
            EntityKind::Ip,
            "192.0.2.1",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7128");
                fields.set("lon", "-74.0060");
                fields.set("marking", "tlp:green");
            },
        );
        let right = entity(
            investigation_id,
            2,
            EntityKind::Ip,
            "192.0.2.2",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "51.5074");
                fields.set("lon", "-0.1278");
                fields.set("marking", "tlp:amber");
            },
        );
        let unmapped = entity(
            investigation_id,
            3,
            EntityKind::Domain,
            "example.test",
            Provenance::Collected,
            |_| {},
        );
        data.relationships.push(Relationship {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            from_id: left.id,
            to_id: right.id,
            kind: "resolves_to".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        });
        data.relationships.push(Relationship {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 2,
            from_id: left.id,
            to_id: unmapped.id,
            kind: "related".into(),
            provenance: Provenance::Analyst,
            confidence: Confidence::Low,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: now(),
            valid_from: None,
            valid_to: None,
        });
        data.entities = vec![left, right, unmapped];
        let view = build_geo_studio(&data, 50.0);
        assert_eq!(view.arcs.len(), 1);
        assert!(view.arcs[0].directed);
        assert_eq!(view.arcs[0].marking, Marking::TlpAmber);
        assert!(view.arcs[0].distance_km > 5000.0);
    }

    #[test]
    fn infrastructure_rollups_count_mapped_and_tlp() {
        let mut data = empty_data();
        let investigation_id = data.investigation.id;
        data.entities.push(entity(
            investigation_id,
            1,
            EntityKind::Ip,
            "192.0.2.10",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7");
                fields.set("lon", "-74.0");
                fields.set("country", "United States");
                fields.set("asn", "64500");
                fields.set("prefix", "192.0.2.0/24");
                fields.set("marking", "tlp:green");
            },
        ));
        data.entities.push(entity(
            investigation_id,
            2,
            EntityKind::Domain,
            "edge.example",
            Provenance::External,
            |fields| {
                fields.set("country", "US");
                fields.set("asn", "AS64500");
                fields.set("marking", "tlp:amber");
            },
        ));
        data.entities.push(entity(
            investigation_id,
            3,
            EntityKind::Asn,
            "AS64500",
            Provenance::Collected,
            |fields| {
                fields.set("country", "US");
            },
        ));
        let view = build_geo_studio(&data, 50.0);
        let us = view
            .countries
            .iter()
            .find(|row| row.key == "US")
            .expect("US rollup");
        assert_eq!(us.entity_count, 3);
        assert_eq!(us.mapped_count, 1);
        assert_eq!(us.unmapped_count, 2);
        assert_eq!(us.tlp_distribution.get("tlp:green"), Some(&1));
        assert_eq!(us.tlp_distribution.get("tlp:amber"), Some(&1));
        let asn = view
            .asns
            .iter()
            .find(|row| row.key == "AS64500")
            .expect("ASN rollup");
        assert_eq!(asn.entity_count, 3);
        let cidr = view
            .cidrs
            .iter()
            .find(|row| row.key == "192.0.2.0/24")
            .expect("CIDR rollup");
        assert_eq!(cidr.mapped_count, 1);
        assert_eq!(view.geojson.feature_type, "FeatureCollection");
        assert!(
            view.geojson
                .features
                .iter()
                .any(|feature| feature.properties.get("feature_role")
                    == Some(&serde_json::Value::String("mapped_point".into())))
        );
    }

    #[test]
    fn skips_absorbed_entities_and_includes_mapped_events() {
        let mut data = empty_data();
        let investigation_id = data.investigation.id;
        let canonical = entity(
            investigation_id,
            1,
            EntityKind::Ip,
            "192.0.2.1",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7128");
                fields.set("lon", "-74.0060");
            },
        );
        let absorbed = entity(
            investigation_id,
            2,
            EntityKind::Ip,
            "192.0.2.2",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "35.0");
                fields.set("lon", "139.0");
            },
        );
        data.resolutions.push(crate::model::Resolution {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            canonical_id: canonical.id,
            constituent_ids: vec![canonical.id, absorbed.id],
            status: crate::model::ResolutionStatus::Active,
            reason: "same host".into(),
            created_by: "analyst".into(),
            created_at: now(),
            unresolved_by: None,
            unresolved_at: None,
            property_writes: Vec::new(),
            source_writes: Vec::new(),
        });
        data.events.push(Event {
            id: Uuid::new_v4(),
            investigation_id,
            seq: 1,
            kind: TimelineKind::Observed,
            title: "Sighting".into(),
            description: String::new(),
            started_at: now(),
            ended_at: None,
            provenance: Provenance::Analyst,
            source_id: None,
            page_id: None,
            fields: {
                let mut fields = Fields::new();
                fields.set("geo_lat", "48.8566");
                fields.set("geo_lon", "2.3522");
                fields
            },
            entity_ids: vec![canonical.id],
            created_at: now(),
        });
        let absorbed_id = absorbed.id;
        data.entities = vec![canonical, absorbed];
        let view = build_geo_studio(&data, 50.0);
        assert_eq!(view.mapped_entities, 1);
        assert_eq!(view.mapped_events, 1);
        assert!(!view.points.iter().any(|point| point.id == absorbed_id));
        assert_eq!(view.total_entities, 1);
    }

    #[test]
    fn as_of_materialize_hides_later_coordinates_and_rollups() {
        let mut original = empty_data();
        let investigation_id = original.investigation.id;
        let asserted_at = chrono::DateTime::parse_from_rfc3339("2024-09-12T10:00:00Z")
            .expect("stamp")
            .with_timezone(&chrono::Utc);
        let mut host = entity(
            investigation_id,
            1,
            EntityKind::Ip,
            "192.0.2.10",
            Provenance::Collected,
            |fields| {
                fields.set("lat", "40.7580");
                fields.set("lon", "-73.9855");
                fields.set("country", "US");
                fields.set("prefix", "192.0.2.0/24");
            },
        );
        host.created_at = asserted_at;
        host.updated_at = asserted_at;
        original.property_assertions = vec![
            assertion(investigation_id, host.id, "lat", "40.7580", asserted_at),
            assertion(investigation_id, host.id, "lon", "-73.9855", asserted_at),
            assertion(investigation_id, host.id, "country", "US", asserted_at),
            assertion(
                investigation_id,
                host.id,
                "prefix",
                "192.0.2.0/24",
                asserted_at,
            ),
        ];
        original.entities.push(host);
        let mut snapshot = original.clone();
        snapshot.property_assertions.clear();
        let known_at = chrono::DateTime::parse_from_rfc3339("2020-01-01T00:00:00Z")
            .expect("known")
            .with_timezone(&chrono::Utc);
        materialize_geo_studio_as_of(
            &original,
            &mut snapshot,
            TemporalQuery::new(known_at, Some(known_at)),
        );
        let view = build_geo_studio(&snapshot, 50.0);
        assert!(view.points.is_empty(), "{view:?}");
        assert!(view.countries.is_empty(), "{view:?}");
        assert!(view.cidrs.is_empty(), "{view:?}");
        assert_eq!(view.mapped_entities, 0);
    }

    fn assertion(
        investigation_id: Uuid,
        entity_id: Uuid,
        key: &str,
        value: &str,
        asserted_at: crate::model::Timestamp,
    ) -> crate::model::PropertyAssertion {
        crate::model::PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id,
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Unknown,
            source_id: None,
            asserted_by: "collector".into(),
            asserted_at,
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        }
    }
}
