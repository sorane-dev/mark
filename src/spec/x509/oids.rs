// SPDX-License-Identifier: MIT OR Apache-2.0

pub(super) fn rdn_oid_short(oid: &str) -> &str {
    match oid {
        "2.5.4.3" => "CN",
        "2.5.4.6" => "C",
        "2.5.4.7" => "L",
        "2.5.4.8" => "ST",
        "2.5.4.10" => "O",
        "2.5.4.11" => "OU",
        "2.5.4.5" => "serialNumber",
        "1.2.840.113549.1.9.1" => "emailAddress",
        "0.9.2342.19200300.100.1.25" => "DC",
        other => other,
    }
}

pub(super) fn is_weak_sig_oid(oid: &str) -> bool {
    matches!(
        oid,
        "1.2.840.113549.1.1.4"   // md5WithRSAEncryption
            | "1.2.840.113549.1.1.5" // sha1WithRSAEncryption
            | "1.2.840.10045.4.1"    // ecdsa-with-SHA1
            | "1.2.840.10040.4.3" // dsa-with-sha1
    )
}

pub(super) fn pqc_oid_note(oid: &str) -> Option<&'static str> {
    match oid {
        "2.16.840.1.101.3.4.3.17" => {
            Some("Post-quantum ML-DSA-44 (FIPS 204 / RFC 9881, NIST Level 2)")
        }
        "2.16.840.1.101.3.4.3.18" => {
            Some("Post-quantum ML-DSA-65 (FIPS 204 / RFC 9881, NIST Level 3)")
        }
        "2.16.840.1.101.3.4.3.19" => {
            Some("Post-quantum ML-DSA-87 (FIPS 204 / RFC 9881, NIST Level 5)")
        }
        "2.16.840.1.101.3.4.3.20"
        | "2.16.840.1.101.3.4.3.21"
        | "2.16.840.1.101.3.4.3.22"
        | "2.16.840.1.101.3.4.3.23"
        | "2.16.840.1.101.3.4.3.24"
        | "2.16.840.1.101.3.4.3.25"
        | "2.16.840.1.101.3.4.3.26"
        | "2.16.840.1.101.3.4.3.27"
        | "2.16.840.1.101.3.4.3.28"
        | "2.16.840.1.101.3.4.3.29"
        | "2.16.840.1.101.3.4.3.30"
        | "2.16.840.1.101.3.4.3.31" => Some("Post-quantum SLH-DSA (FIPS 205 / RFC 9909)"),
        "2.16.840.1.101.3.4.4.1" | "2.16.840.1.101.3.4.4.2" | "2.16.840.1.101.3.4.4.3" => {
            Some("Post-quantum ML-KEM (FIPS 203 / RFC 9935)")
        }
        _ => None,
    }
}

pub(super) fn oid_display_name(oid: &str) -> String {
    match oid {
        // Signature algorithms
        "1.2.840.113549.1.1.4" => "md5WithRSAEncryption".into(),
        "1.2.840.113549.1.1.5" => "sha1WithRSAEncryption".into(),
        "1.2.840.113549.1.1.11" => "sha256WithRSAEncryption".into(),
        "1.2.840.113549.1.1.12" => "sha384WithRSAEncryption".into(),
        "1.2.840.113549.1.1.13" => "sha512WithRSAEncryption".into(),
        "1.2.840.113549.1.1.10" => "RSASSA-PSS".into(),
        "1.2.840.10045.4.1" => "ecdsa-with-SHA1".into(),
        "1.2.840.10045.4.3.2" => "ecdsa-with-SHA256".into(),
        "1.2.840.10045.4.3.3" => "ecdsa-with-SHA384".into(),
        "1.2.840.10045.4.3.4" => "ecdsa-with-SHA512".into(),
        "1.3.101.112" => "Ed25519".into(),
        "1.3.101.113" => "Ed448".into(),
        // Curves
        "1.2.840.10045.3.1.7" => "P-256 (secp256r1)".into(),
        "1.3.132.0.34" => "P-384 (secp384r1)".into(),
        "1.3.132.0.35" => "P-521 (secp521r1)".into(),
        // PQC (FIPS 203/204/205)
        "2.16.840.1.101.3.4.3.17" => "ML-DSA-44".into(),
        "2.16.840.1.101.3.4.3.18" => "ML-DSA-65".into(),
        "2.16.840.1.101.3.4.3.19" => "ML-DSA-87".into(),
        "2.16.840.1.101.3.4.3.20" => "SLH-DSA-SHA2-128s".into(),
        "2.16.840.1.101.3.4.3.21" => "SLH-DSA-SHA2-128f".into(),
        "2.16.840.1.101.3.4.3.22" => "SLH-DSA-SHA2-192s".into(),
        "2.16.840.1.101.3.4.3.23" => "SLH-DSA-SHA2-192f".into(),
        "2.16.840.1.101.3.4.3.24" => "SLH-DSA-SHA2-256s".into(),
        "2.16.840.1.101.3.4.3.25" => "SLH-DSA-SHA2-256f".into(),
        "2.16.840.1.101.3.4.3.26" => "SLH-DSA-SHAKE-128s".into(),
        "2.16.840.1.101.3.4.3.27" => "SLH-DSA-SHAKE-128f".into(),
        "2.16.840.1.101.3.4.3.28" => "SLH-DSA-SHAKE-192s".into(),
        "2.16.840.1.101.3.4.3.29" => "SLH-DSA-SHAKE-192f".into(),
        "2.16.840.1.101.3.4.3.30" => "SLH-DSA-SHAKE-256s".into(),
        "2.16.840.1.101.3.4.3.31" => "SLH-DSA-SHAKE-256f".into(),
        "2.16.840.1.101.3.4.4.1" => "ML-KEM-512".into(),
        "2.16.840.1.101.3.4.4.2" => "ML-KEM-768".into(),
        "2.16.840.1.101.3.4.4.3" => "ML-KEM-1024".into(),
        // Extended Key Usage
        "1.3.6.1.5.5.7.3.1" => "serverAuth".into(),
        "1.3.6.1.5.5.7.3.2" => "clientAuth".into(),
        "1.3.6.1.5.5.7.3.3" => "codeSigning".into(),
        "1.3.6.1.5.5.7.3.4" => "emailProtection".into(),
        "1.3.6.1.5.5.7.3.8" => "timeStamping".into(),
        "1.3.6.1.5.5.7.3.9" => "OCSPSigning".into(),
        other => other.to_owned(),
    }
}
