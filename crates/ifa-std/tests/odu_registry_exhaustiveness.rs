use ifa_types::domain::OduDomain;
use ifa_types::odu_metadata::ODU_METHODS;

fn dispatcher_slice<'a>(src: &'a str, fn_name: &str) -> &'a str {
    let sig = format!("fn {fn_name}(");
    let start = src
        .find(&sig)
        .unwrap_or_else(|| panic!("missing dispatcher function '{fn_name}' in vm_registry.rs"));
    let rest = &src[start..];
    // Find the next top-level or impl-level `fn dispatch_` marker to bound this function body.
    let end = rest[sig.len()..]
        .find("\nfn dispatch_")
        .or_else(|| rest[sig.len()..].find("\n    fn dispatch_"))
        .map(|off| sig.len() + off)
        .unwrap_or(rest.len());
    &rest[..end]
}

fn domain_dispatcher_name(domain: OduDomain) -> Option<&'static str> {
    match domain {
        OduDomain::Ogbe => Some("dispatch_ogbe"),
        OduDomain::Oyeku => Some("dispatch_oyeku"),
        OduDomain::Iwori => Some("dispatch_iwori"),
        OduDomain::Odi => Some("dispatch_odi"),
        OduDomain::Irosu => Some("dispatch_irosu"),
        OduDomain::Owonrin => Some("dispatch_owonrin"),
        OduDomain::Obara => Some("dispatch_obara"),
        OduDomain::Okanran => Some("dispatch_okanran"),
        OduDomain::Ogunda => Some("dispatch_ogunda"),
        OduDomain::Osa => Some("dispatch_osa"),
        OduDomain::Ika => Some("dispatch_ika"),
        OduDomain::Oturupon => Some("dispatch_oturupon"),
        OduDomain::Otura => Some("dispatch_otura"),
        OduDomain::Irete => Some("dispatch_irete"),
        OduDomain::Ose => Some("dispatch_ose"),
        OduDomain::Ofun => Some("dispatch_ofun"),
        _ => None,
    }
}

#[test]
fn test_every_odu_method_has_vm_registry_dispatch_arm() {
    let src = include_str!("../src/vm_registry.rs");
    let ose_src = include_str!("../src/odu/ose.rs");
    let mut missing = Vec::new();

    for (domain, methods) in ODU_METHODS {
        let Some(fn_name) = domain_dispatcher_name(*domain) else {
            continue;
        };
        let body = dispatcher_slice(src, fn_name);
        let extra = if *domain == OduDomain::Ose {
            ose_src
        } else {
            ""
        };
        for m in *methods {
            let yoruba_pat = format!("\"{}\"", m.yoruba);
            let english_pat = format!("\"{}\"", m.english);
            let has_yoruba = body.contains(&yoruba_pat) || extra.contains(&yoruba_pat);
            let has_english = body.contains(&english_pat) || extra.contains(&english_pat);
            if !has_yoruba && !has_english {
                missing.push(format!(
                    "{domain:?}.{} / {} (0x{:04X}) missing in {fn_name}",
                    m.yoruba, m.english, m.method_id
                ));
            }
        }
    }

    assert!(
        missing.is_empty(),
        "ODU_METHODS entries missing from vm_registry.rs:\n{}",
        missing.join("\n")
    );
}
