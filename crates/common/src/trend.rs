//! Downsampled history: one value per time bucket, for the 24 h, 7 d and 30 d views.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Range {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl Range {
    pub fn label(self) -> &'static str {
        match self {
            Range::Day => "24h",
            Range::Week => "7d",
            Range::Month => "30d",
        }
    }

    pub fn bucket_secs(self) -> i64 {
        match self {
            Range::Day => 5 * 60,
            Range::Week => 30 * 60,
            Range::Month => 2 * 60 * 60,
        }
    }

    pub fn buckets(self) -> i64 {
        match self {
            Range::Day => 288,
            Range::Week => 336,
            Range::Month => 360,
        }
    }
}

/// One extreme (highest or lowest) within a bucket, never an average.
/// Percent, and bytes per second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TrendValues {
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
    /// The root disk, or the first one.
    pub disk: Option<f64>,
    pub rx: Option<f64>,
    pub tx: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrendPoint {
    /// Start of the bucket.
    pub time: DateTime<Utc>,
    /// All empty when the probe sent nothing.
    #[serde(flatten)]
    pub values: TrendValues,
    /// The lowest values, so that graphs can show the full swing.
    #[serde(default)]
    pub low: TrendValues,
}
