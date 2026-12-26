use crate::disks::Drive;
use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Default, serde::Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub model_name: Option<String>,
    pub serial_number: Option<String>,
    pub user_capacity: Option<Capacity>,
    pub rotation_rate: Option<u32>,
    pub smart_status: Option<Status>,
    pub temperature: Option<Temperature>,
    pub power_on_time: Option<Power>,
    pub power_cycle_count: Option<u64>,
    #[serde(rename = "nvme_smart_health_information_log")]
    pub nvme: Option<NvmeHealth>,
    pub ata_smart_data: Option<Ata>,
    pub ata_smart_attributes: Option<Attributes>,
    exit_bits: u8,
}

#[derive(Debug, serde::Serialize, Deserialize)]
pub struct NvmeHealth {
    pub percentage_used: Option<u8>,
    pub data_units_written: Option<u64>,
    pub data_units_read: Option<u64>,
    pub available_spare: Option<u8>,
    pub available_spare_threshold: Option<u8>,
}

#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Capacity {
    pub bytes: u64,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Status {
    pub passed: Option<bool>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Temperature {
    pub current: Option<i32>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Power {
    pub hours: Option<u64>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Ata {
    pub self_test: Option<SelfTest>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct SelfTest {
    pub status: Option<TestStatus>,
    pub polling_minutes: Option<Minutes>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct TestStatus {
    string: Option<String>,
}

impl TestStatus {
    pub fn description(&self) -> Option<&'static str> {
        let status = self.string.as_ref()?.to_ascii_lowercase();
        Some(
            if status.contains("no self-test") || status.contains("never been run") {
                if status.contains("without error") {
                    "Hatasız tamamlandı veya henüz sınama yapılmadı"
                } else {
                    "Henüz sınama yapılmadı"
                }
            } else if status.contains("without error") || status.contains("successfully") {
                "Hatasız tamamlandı"
            } else if status.contains("in progress") {
                "Devam ediyor"
            } else if status.contains("aborted") {
                "İptal edildi"
            } else if status.contains("interrupted") {
                "Kesintiye uğradı"
            } else if status.contains("read failure") {
                "Okuma hatası"
            } else if status.contains("fail")
                || status.contains("error")
                || status.contains("fatal")
            {
                "Hata oluştu"
            } else {
                return None;
            },
        )
    }
}

#[derive(Debug, serde::Serialize, Deserialize, Default)]
pub struct Minutes {
    pub short: Option<u64>,
    pub extended: Option<u64>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Attributes {
    #[serde(default)]
    pub table: Vec<Attribute>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Attribute {
    pub id: u8,
    #[serde(default)]
    pub name: String,
    pub value: Option<u16>,
    pub worst: Option<u16>,
    pub thresh: Option<u16>,
    pub raw: Option<Raw>,
}
#[derive(Debug, serde::Serialize, Deserialize)]
pub struct Raw {
    string: Option<String>,
    value: Option<u64>,
}

impl Attribute {
    pub fn display_raw(&self) -> &str {
        self.raw
            .as_ref()
            .and_then(|r| r.string.as_deref())
            .unwrap_or("—")
    }
    pub fn description(&self) -> &'static str {
        match self.id {
            1 => "Ham okuma hataları",
            3 => "Dönüş hızına ulaşma süresi",
            4 => "Başlatma ve durdurma sayısı",
            5 => "Yeniden eşlenen sektörler",
            7 => "Konumlandırma hataları",
            9 => "Toplam çalışma saati",
            10 => "Motor başlatma denemeleri",
            12 => "Güç döngüsü sayısı",
            187 => "Bildirilen düzeltilemez hatalar",
            188 => "Komut zaman aşımları",
            190 => "Hava akışı sıcaklığı",
            192 => "Acil kafa park etme sayısı",
            193 => "Kafa park döngüleri",
            194 => "Disk sıcaklığı",
            196 => "Yeniden eşleme işlemleri",
            197 => "Eşleme bekleyen sektörler",
            198 => "Düzeltilemeyen sektörler",
            199 => "Veri aktarımında CRC hataları",
            241 => "Yazılan mantıksal bloklar",
            242 => "Okunan mantıksal bloklar",
            _ => "Üreticiye özgü değer",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Health {
    Unknown,
    Healthy,
    Warning,
    Critical,
}

impl Report {
    pub fn rows(&self) -> &[Attribute] {
        self.ata_smart_attributes.as_ref().map_or(&[], |a| &a.table)
    }
    pub fn self_test(&self) -> Option<&SelfTest> {
        self.ata_smart_data.as_ref()?.self_test.as_ref()
    }
    pub fn minutes(&self) -> Option<&Minutes> {
        self.self_test()?.polling_minutes.as_ref()
    }
    pub fn kind(&self) -> &'static str {
        if self.rotation_rate.unwrap_or(0) > 0 {
            "HDD"
        } else {
            "SSD"
        }
    }
    fn passed(&self) -> Option<bool> {
        self.smart_status.as_ref()?.passed
    }

    pub fn health(&self) -> (Health, String) {
        let mut critical = self.passed() == Some(false) || self.exit_bits & 0x18 != 0;
        let mut notes = Vec::new();
        if critical {
            notes.push("SMART sağlık denetimi başarısız.".into());
        }
        for row in self.rows() {
            let Some(raw) = &row.raw else { continue };
            let Some(n) = raw
                .value
                .or_else(|| row.display_raw().split_whitespace().next()?.parse().ok())
            else {
                continue;
            };
            if n == 0 {
                continue;
            }
            match row.id {
                5 => notes.push(format!("{n} sektör yeniden eşlendi.")),
                197 => notes.push(format!("{n} sektör eşleme bekliyor.")),
                198 => {
                    critical = true;
                    notes.push(format!("{n} sektör düzeltilemedi."));
                }
                199 => notes.push(format!("{n} CRC hatası. Kabloyu kontrol edin.")),
                _ => {}
            }
        }
        if self.exit_bits & 0xe0 != 0 {
            notes.push("SMART geçmişinde hata var.".into());
        }
        if self.exit_bits & 4 != 0 {
            notes.push("Bazı SMART verileri okunamadı.".into());
        }
        if critical {
            notes.push("Verilerinizi yedekleyin.".into());
        }
        let level = if critical {
            Health::Critical
        } else if !notes.is_empty() {
            Health::Warning
        } else if self.passed() == Some(true) {
            notes.push("SMART denetimi başarılı. İzlenen değerlerde sorun görülmedi.".into());
            Health::Healthy
        } else {
            notes.push("Disk, SMART sağlık durumunu bildirmedi.".into());
            Health::Unknown
        };
        (level, notes.join(" "))
    }
}

pub fn read(drive: &Drive) -> Result<Report, String> {
    let binary = crate::deps::tool("smartctl")?;
    probe(drive, |args| {
        let result = Command::new(&binary)
            .args(args)
            .output()
            .map_err(|_| "smartctl çalıştırılamadı.")?;
        Ok((
            result.status.code().ok_or("Okuma kesildi.")? as u8,
            result.stdout,
        ))
    })
}

fn probe(
    drive: &Drive,
    mut run: impl FnMut(&[&str]) -> Result<(u8, Vec<u8>), String>,
) -> Result<Report, String> {
    let modes: &[&str] = if drive.tran.as_deref() == Some("usb") {
        &["sat", "auto", "sat,12", "usbjmicron"]
    } else {
        &[""]
    };
    let path = drive.path();
    let mut partial = None;
    for mode in modes {
        let mut args = vec!["-j", "-a"];
        if !mode.is_empty() {
            args.extend(["-d", *mode]);
        }
        args.push(&path);
        let (code, bytes) = run(&args)?;
        if code & 3 != 0 {
            continue;
        }
        let Ok(mut report) = serde_json::from_slice::<Report>(&bytes) else {
            continue;
        };
        report.exit_bits = code;
        // Health and error-log bits are data, not transport failures.
        if report.passed().is_some() || !report.rows().is_empty() || code & 0x18 != 0 {
            return Ok(report);
        }
        if report.nvme.is_some()
            || report.self_test().is_some()
            || report.temperature.is_some()
            || report.power_on_time.is_some()
            || report.power_cycle_count.is_some()
        {
            partial.get_or_insert(report);
        }
    }
    partial.ok_or_else(|| "SMART okunamadı. Bağlantıyı ve disk desteğini kontrol edin.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drive(bus: &str) -> Drive {
        Drive {
            name: "sda".into(),
            model: None,
            tran: Some(bus.into()),
            size: 1_000_000_000_000,
            ..Default::default()
        }
    }
    #[test]
    fn parses_ata_and_uses_formatted_raw_only() {
        let r:Report=serde_json::from_str(r#"{
          "model_name":"Example","serial_number":"AB","user_capacity":{"bytes":1000000000000},
          "rotation_rate":5400,"smart_status":{"passed":true},"temperature":{"current":34},
          "power_on_time":{"hours":12345},"power_cycle_count":120,
          "ata_smart_data":{"self_test":{"status":{"string":"Completed without error"},"polling_minutes":{"short":2,"extended":110}}},
          "ata_smart_attributes":{"table":[
          {"id":194,"name":"Temperature_Celsius","raw":{"value":987654321,"string":"34 (Min/Max 19/46)"}},
          {"id":3,"raw":{"value":456789,"string":"1400 (Average 1300)"}},
          {"id":9,"raw":{"value":12345}}]}}"#).unwrap();
        assert_eq!(r.kind(), "HDD");
        assert_eq!(r.health().0, Health::Healthy);
        assert_eq!(
            r.self_test()
                .unwrap()
                .status
                .as_ref()
                .unwrap()
                .description(),
            Some("Hatasız tamamlandı")
        );
        assert_eq!(r.minutes().unwrap().short, Some(2));
        assert_eq!(r.minutes().unwrap().extended, Some(110));
        assert_eq!(r.rows()[0].display_raw(), "34 (Min/Max 19/46)");
        assert_eq!(r.rows()[1].display_raw(), "1400 (Average 1300)");
        assert_eq!(r.rows()[2].display_raw(), "—");
        assert_eq!(r.user_capacity.unwrap().bytes, 1000000000000);
        assert_eq!(r.temperature.unwrap().current, Some(34));
        assert_eq!(r.power_on_time.unwrap().hours, Some(12345));
        assert_eq!(r.power_cycle_count, Some(120));
    }
    #[test]
    fn absent_status_is_unknown() {
        for data in ["{}", r#"{"rotation_rate":0}"#] {
            let r: Report = serde_json::from_str(data).unwrap();
            assert_eq!(r.kind(), "SSD");
            assert_eq!(r.health().0, Health::Unknown);
        }
    }
    #[test]
    fn warnings_override_pass() {
        for (id, word, level) in [
            (5, "yeniden", Health::Warning),
            (197, "bekliyor", Health::Warning),
            (198, "düzeltilemedi", Health::Critical),
            (199, "CRC", Health::Warning),
        ] {
            let r: Report =
                serde_json::from_value(serde_json::json!({"smart_status":{"passed":true},
            "ata_smart_attributes":{"table":[{"id":id,"raw":{"value":2,"string":"2"}}]}}))
                .unwrap();
            assert_eq!(r.health().0, level);
            assert!(r.health().1.contains(word));
        }
    }
    #[test]
    fn usb_retries_until_valid_even_when_failing_health() {
        let mut seen = vec![];
        let r = probe(&drive("usb"), |args| {
            assert_eq!(&args[..3], ["-j", "-a", "-d"]);
            assert_eq!(args[4], "/dev/sda");
            seen.push(args[3].to_string());
            Ok(match args[3] {
                "sat" => (2, vec![]),
                "auto" => (0, b"{}".to_vec()),
                "sat,12" => (4, b"bad".to_vec()),
                _ => (8, br#"{"smart_status":{"passed":false}}"#.to_vec()),
            })
        })
        .unwrap();
        assert_eq!(seen, ["sat", "auto", "sat,12", "usbjmicron"]);
        assert_eq!(r.health().0, Health::Critical);
    }
    #[test]
    fn stops_on_command_error() {
        let mut count = 0;
        assert!(
            probe(&drive("usb"), |_| {
                count += 1;
                Err("smartctl çalıştırılamadı.".into())
            })
            .is_err()
        );
        assert_eq!(count, 1);
    }
    #[test]
    fn ambiguous_test_status_does_not_claim_a_pass() {
        let status = TestStatus {
            string: Some("The previous self-test routine completed without error or no self-test has ever been run.".into()),
        };
        assert_eq!(
            status.description(),
            Some("Hatasız tamamlandı veya henüz sınama yapılmadı")
        );
    }
    #[test]
    fn nvme_log_alone_is_a_valid_snapshot() {
        let report = probe(&drive("nvme"), |_| {
            Ok((
                0,
                br#"{
            "nvme_smart_health_information_log": {
                "percentage_used":103, "data_units_written":2000000,
                "data_units_read":500000, "available_spare":98,
                "available_spare_threshold":10
            }
        }"#
                .to_vec(),
            ))
        })
        .unwrap();
        assert_eq!(report.health().0, Health::Unknown);
        let log = report.nvme.unwrap();
        assert_eq!(log.percentage_used, Some(103));
        assert_eq!(log.data_units_written, Some(2000000));
        assert_eq!(log.data_units_read, Some(500000));
        assert_eq!(log.available_spare, Some(98));
        assert_eq!(log.available_spare_threshold, Some(10));
    }
    #[test]
    fn nvme_without_ata() {
        let r = probe(&drive("nvme"), |args| {
            assert_eq!(args, ["-j", "-a", "/dev/sda"]);
            Ok((
                0,
                br#"{"smart_status":{"passed":true},"temperature":{"current":42}}"#.to_vec(),
            ))
        })
        .unwrap();
        assert_eq!(r.health().0, Health::Healthy);
        assert!(r.rows().is_empty());
    }
}
