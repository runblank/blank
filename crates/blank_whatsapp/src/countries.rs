//! The countries of the world, by their names, by their codes of two letters and by their calling codes.

use crate::rules::address::NOT_IN_THE_US;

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

/// The calling codes, each before the country that has it. Behind +1 it is the area that tells
/// the United States from Canada and the islands, and behind +7 the first digit tells
/// Kazakhstan from Russia.
const CALLING: &str = "\
    1 US; 1242 BS; 1246 BB; 1264 AI; 1268 AG; 1284 VG; 1340 VI; 1345 KY; 1441 BM; 1473 GD; \
    1649 TC; 1658 JM; 1664 MS; 1670 MP; 1671 GU; 1684 AS; 1721 SX; 1758 LC; 1767 DM; 1784 VC; \
    1787 PR; 1809 DO; 1829 DO; 1849 DO; 1868 TT; 1869 KN; 1876 JM; 1939 PR; 20 EG; 211 SS; 212 \
    MA; 213 DZ; 216 TN; 218 LY; 220 GM; 221 SN; 222 MR; 223 ML; 224 GN; 225 CI; 226 BF; 227 \
    NE; 228 TG; 229 BJ; 230 MU; 231 LR; 232 SL; 233 GH; 234 NG; 235 TD; 236 CF; 237 CM; 238 \
    CV; 239 ST; 240 GQ; 241 GA; 242 CG; 243 CD; 244 AO; 245 GW; 248 SC; 249 SD; 250 RW; 251 \
    ET; 252 SO; 253 DJ; 254 KE; 255 TZ; 256 UG; 257 BI; 258 MZ; 260 ZM; 261 MG; 262 RE; 263 \
    ZW; 264 NA; 265 MW; 266 LS; 267 BW; 268 SZ; 269 KM; 27 ZA; 290 SH; 291 ER; 297 AW; 298 FO; \
    299 GL; 30 GR; 31 NL; 32 BE; 33 FR; 34 ES; 350 GI; 351 PT; 352 LU; 353 IE; 354 IS; 355 AL; \
    356 MT; 357 CY; 358 FI; 359 BG; 36 HU; 370 LT; 371 LV; 372 EE; 373 MD; 374 AM; 375 BY; 376 \
    AD; 377 MC; 378 SM; 380 UA; 381 RS; 382 ME; 385 HR; 386 SI; 387 BA; 389 MK; 39 IT; 40 RO; \
    41 CH; 420 CZ; 421 SK; 423 LI; 43 AT; 44 GB; 45 DK; 46 SE; 47 NO; 48 PL; 49 DE; 500 FK; \
    501 BZ; 502 GT; 503 SV; 504 HN; 505 NI; 506 CR; 507 PA; 508 PM; 509 HT; 51 PE; 52 MX; 53 \
    CU; 54 AR; 55 BR; 56 CL; 57 CO; 58 VE; 590 GP; 591 BO; 592 GY; 593 EC; 594 GF; 595 PY; 596 \
    MQ; 597 SR; 598 UY; 599 CW; 60 MY; 61 AU; 62 ID; 63 PH; 64 NZ; 65 SG; 66 TH; 670 TL; 672 \
    NF; 673 BN; 674 NR; 675 PG; 676 TO; 677 SB; 678 VU; 679 FJ; 680 PW; 681 WF; 682 CK; 683 \
    NU; 685 WS; 686 KI; 687 NC; 688 TV; 689 PF; 690 TK; 691 FM; 692 MH; 7 RU; 76 KZ; 77 KZ; 81 \
    JP; 82 KR; 84 VN; 850 KP; 852 HK; 853 MO; 855 KH; 856 LA; 86 CN; 880 BD; 886 TW; 90 TR; 91 \
    IN; 92 PK; 93 AF; 94 LK; 95 MM; 960 MV; 961 LB; 962 JO; 963 SY; 964 IQ; 965 KW; 966 SA; \
    967 YE; 968 OM; 970 PS; 971 AE; 972 IL; 973 BH; 974 QA; 975 BT; 976 MN; 977 NP; 98 IR; 992 \
    TJ; 993 TM; 994 AZ; 995 GE; 996 KG; 998 UZ";

/// The country of a phone number with its country code, by the code of two letters.
pub fn country_of_phone(phone: &str) -> Option<&'static str> {
    let digits = crate::digits(phone);
    let has = |code: &str| {
        let mut known = CALLING.split("; ").filter_map(|one| one.split_once(' '));
        known
            .find(|(known, _)| *known == code)
            .map(|(_, country)| country)
    };
    let longest = digits.len().min(4);
    let found = (1..=longest)
        .rev()
        .find_map(|end| has(digits.get(..end)?))?;
    let area = || digits.get(1..4)?.parse::<u16>().ok();
    let canadian = |area: u16| NOT_IN_THE_US.contains(&area);
    Some(if found == "US" && area().is_some_and(canadian) {
        "CA"
    } else {
        found
    })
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
    #[test]
    fn a_phone_number_tells_its_country() {
        for (phone, country) in [
            ("+91 90000 12345", "IN"),
            ("971501234567", "AE"),
            ("+1 212 555 0100", "US"),
            ("+1 416 555 0100", "CA"),
            ("+1 809 555 0100", "DO"),
            ("+7 701 123 4567", "KZ"),
            ("+7 912 123 4567", "RU"),
        ] {
            assert_eq!(country_of_phone(phone), Some(country), "{phone}");
        }
        assert_eq!(country_of_phone(""), None);
        let codes = CALLING.split("; ").filter_map(|one| one.split_once(' '));
        for (_, country) in codes {
            assert!(country_name(country).is_some(), "{country}");
        }
    }
}
