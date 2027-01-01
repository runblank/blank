//! The countries of the world, by their names and by their codes of two letters.

/// Every country as its code and its name, in the order of the names.
const COUNTRIES: &str = "\
    AF Afghanistan; AX Åland Islands; AL Albania; DZ Algeria; AS American Samoa; AD Andorra; AO \
    Angola; AI Anguilla; AG Antigua and Barbuda; AR Argentina; AM Armenia; AW Aruba; AU \
    Australia; AT Austria; AZ Azerbaijan; BS Bahamas; BH Bahrain; BD Bangladesh; BB Barbados; BY \
    Belarus; BE Belgium; BZ Belize; BJ Benin; BM Bermuda; BT Bhutan; BO Bolivia; BA Bosnia and \
    Herzegovina; BW Botswana; BR Brazil; VG British Virgin Islands; BN Brunei; BG Bulgaria; BF \
    Burkina Faso; BI Burundi; KH Cambodia; CM Cameroon; CA Canada; CV Cape Verde; BQ Caribbean \
    Netherlands; KY Cayman Islands; CF Central African Republic; TD Chad; CL Chile; CN China; CX \
    Christmas Island; CC Cocos (Keeling) Islands; CO Colombia; KM Comoros; CK Cook Islands; CR \
    Costa Rica; HR Croatia; CU Cuba; CW Curaçao; CY Cyprus; CZ Czechia; CI Côte d'Ivoire; CD \
    Democratic Republic of the Congo; DK Denmark; DJ Djibouti; DM Dominica; DO Dominican \
    Republic; EC Ecuador; EG Egypt; SV El Salvador; GQ Equatorial Guinea; ER Eritrea; EE \
    Estonia; SZ Eswatini; ET Ethiopia; FK Falkland Islands; FO Faroe Islands; FJ Fiji; FI \
    Finland; FR France; GF French Guiana; PF French Polynesia; GA Gabon; GM Gambia; GE Georgia; \
    DE Germany; GH Ghana; GI Gibraltar; GR Greece; GL Greenland; GD Grenada; GP Guadeloupe; GU \
    Guam; GT Guatemala; GG Guernsey; GN Guinea; GW Guinea-Bissau; GY Guyana; HT Haiti; HN \
    Honduras; HK Hong Kong; HU Hungary; IS Iceland; IN India; ID Indonesia; IR Iran; IQ Iraq; IE \
    Ireland; IM Isle of Man; IL Israel; IT Italy; JM Jamaica; JP Japan; JE Jersey; JO Jordan; KZ \
    Kazakhstan; KE Kenya; KI Kiribati; KW Kuwait; KG Kyrgyzstan; LA Laos; LV Latvia; LB Lebanon; \
    LS Lesotho; LR Liberia; LY Libya; LI Liechtenstein; LT Lithuania; LU Luxembourg; MO Macau; \
    MG Madagascar; MW Malawi; MY Malaysia; MV Maldives; ML Mali; MT Malta; MH Marshall Islands; \
    MQ Martinique; MR Mauritania; MU Mauritius; YT Mayotte; MX Mexico; FM Micronesia; MD \
    Moldova; MC Monaco; MN Mongolia; ME Montenegro; MS Montserrat; MA Morocco; MZ Mozambique; MM \
    Myanmar; NA Namibia; NR Nauru; NP Nepal; NL Netherlands; NC New Caledonia; NZ New Zealand; \
    NI Nicaragua; NE Niger; NG Nigeria; NU Niue; NF Norfolk Island; KP North Korea; MK North \
    Macedonia; MP Northern Mariana Islands; NO Norway; OM Oman; PK Pakistan; PW Palau; PS \
    Palestine; PA Panama; PG Papua New Guinea; PY Paraguay; PE Peru; PH Philippines; PN \
    Pitcairn; PL Poland; PT Portugal; PR Puerto Rico; QA Qatar; CG Republic of the Congo; RO \
    Romania; RU Russia; RW Rwanda; RE Réunion; BL Saint Barthélemy; SH Saint Helena; KN Saint \
    Kitts and Nevis; LC Saint Lucia; MF Saint Martin; PM Saint Pierre and Miquelon; VC Saint \
    Vincent and the Grenadines; WS Samoa; SM San Marino; ST Sao Tome and Principe; SA Saudi \
    Arabia; SN Senegal; RS Serbia; SC Seychelles; SL Sierra Leone; SG Singapore; SX Sint \
    Maarten; SK Slovakia; SI Slovenia; SB Solomon Islands; SO Somalia; ZA South Africa; KR South \
    Korea; SS South Sudan; ES Spain; LK Sri Lanka; SD Sudan; SR Suriname; SJ Svalbard and Jan \
    Mayen; SE Sweden; CH Switzerland; SY Syria; TW Taiwan; TJ Tajikistan; TZ Tanzania; TH \
    Thailand; TL Timor-Leste; TG Togo; TK Tokelau; TO Tonga; TT Trinidad and Tobago; TN Tunisia; \
    TR Turkey; TM Turkmenistan; TC Turks and Caicos Islands; TV Tuvalu; VI US Virgin Islands; UG \
    Uganda; UA Ukraine; AE United Arab Emirates; GB United Kingdom; US United States; UY \
    Uruguay; UZ Uzbekistan; VU Vanuatu; VA Vatican City; VE Venezuela; VN Vietnam; WF Wallis and \
    Futuna; EH Western Sahara; YE Yemen; ZM Zambia; ZW Zimbabwe";

/// Each country: its code and its name.
pub fn countries() -> impl Iterator<Item = (&'static str, &'static str)> {
    COUNTRIES
        .split("; ")
        .filter_map(|country| country.split_once(' '))
}

/// The code of a country that is given by its name or by its code.
pub fn country_code(named: &str) -> Option<&'static str> {
    let named = named.trim();
    let is = |(code, name): &(&str, &str)| {
        code.eq_ignore_ascii_case(named) || name.eq_ignore_ascii_case(named)
    };
    countries().find(is).map(|(code, _)| code)
}

/// The name of a country by its code.
pub fn country_name(code: &str) -> Option<&'static str> {
    let found = countries().find(|(known, _)| *known == code);
    found.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_is_found_by_name_and_code() {
        assert_eq!(country_code("united arab emirates"), Some("AE"));
        assert_eq!(country_code("IN"), Some("IN"));
        assert_eq!(country_code("Atlantis"), None);
        assert_eq!(country_name("GB"), Some("United Kingdom"));
        assert!(countries().all(|(code, name)| code.len() == 2 && !name.is_empty()));
    }
}
