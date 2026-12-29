#!/usr/bin/env python3
"""Generate pure-Rust CLDR data tables for zenith-intl from official cldr-json.

Zero hand-typed locale, plural, date, or currency values live in this script.
Every input file is verified against its pinned SHA-256 before parsing, and
any CLDR pattern token outside our supported subset stops generation with a
non-zero exit code.

Usage:
  python3 scripts/generate_cldr.py --cldr-dir /tmp/cldr-49.1.0 --out src/data_generated.rs
  python3 scripts/generate_cldr.py --cldr-dir /tmp/cldr-49.1.0 --out src/data_generated.rs --check
  python3 scripts/generate_cldr.py --cldr-dir /tmp/cldr-49.1.0 --fetch --out src/data_generated.rs
"""
from __future__ import annotations

import argparse
import difflib
import hashlib
import json
import re
import sys
import urllib.request
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

CLDR_VERSION = "49.1.0"
CLDR_BASE_URL = f"https://raw.githubusercontent.com/unicode-org/cldr-json/{CLDR_VERSION}"
CLDR_SOURCE = f"https://github.com/unicode-org/cldr-json/tree/{CLDR_VERSION}"
ISO4217_REL = "iso4217-list-one.xml"
ISO4217_URL = "https://www.six-group.com/dam/download/financial-information/data-center/iso-currrency/lists/list-one.xml"
ISO4217_SHA256 = "33139b438657d1cee116ba737807ea71d19d6de4b90f799a09c56f0cc6a1b0ff"
GENERATED_DATE = "2026-12-28"

# Pinned SHA-256 digests for every input file read from cldr-json 49.1.0.
PINNED_SHA256: dict[str, str] = {
    "LICENSE": "220ba0e1c43b99530d2d5bdb892a99dca0989414f51ab695ecd90163eaa1ec3b",
    "cldr-json/cldr-core/supplemental/currencyData.json": "c187138fb1a91508056924caa7e11a63d4d579c2f34176949afa817f7ed63715",
    "cldr-json/cldr-core/supplemental/likelySubtags.json": "95447c75a7e54f7f9900f696ca96881aa2f6fab26d3c1f897f5f3c2a21e876fb",
    "cldr-json/cldr-core/supplemental/plurals.json": "166cc4c4d7f45a3888c781e4e48974aab40f50bd42e592eacdcc79419f280353",
    "cldr-json/cldr-numbers-full/main/ar-SA/numbers.json": "1524aabf596f00e375a998dbdbeab5a2b71015ca72663f44df26422af46d9ca7",
    "cldr-json/cldr-numbers-full/main/ar-SA/currencies.json": "94af76c4333c081b8175c3e35a07b496544cc9f235eea72c7dc3f5deee38c7e0",
    "cldr-json/cldr-dates-full/main/ar-SA/ca-gregorian.json": "ffb788d15cf6307aa8f27e964717163f805a0d16c8eea44a3f136198e3382bc9",
    "cldr-json/cldr-dates-full/main/ar-BH/ca-gregorian.json": "8707a2d9cb1b64218a14b20c14780369a08e129251bbd75cd030cae6330bc9c3",
    "cldr-json/cldr-dates-full/main/ar-KW/ca-gregorian.json": "45fe8bfd8d34fda9152b59dc794a14d336ad75090c54a4ee9f0cff1fc8ee4d68",
    "cldr-json/cldr-dates-full/main/ar-OM/ca-gregorian.json": "b0b0fe43fbcc7897af7755f704cccc04fbf177177aec640a9c9932fff0bbbd7d",
    "cldr-json/cldr-dates-full/main/ar-QA/ca-gregorian.json": "326c98ba139ce7dc82cba0febba9350cb02eb7c648396aa74c9aa841e32590c5",
    "cldr-json/cldr-dates-full/main/de-AT/ca-gregorian.json": "cbfc09dde54cc12874254317bb66426df3d5d5703a69964d71bec9f6fbcca73a",
    "cldr-json/cldr-dates-full/main/de-CH/ca-gregorian.json": "7de8857ce2dd9339c5155f24c45f73a1827064e02d4273092258005209669af2",
    "cldr-json/cldr-dates-full/main/de/ca-gregorian.json": "0ce683becd73d18ab80a9224e02d40ae5ece0b06e6a4da402382bb8defe95aa4",
    "cldr-json/cldr-dates-full/main/en-AU/ca-gregorian.json": "e5430b7f04b2408ff3df929fe92b60ab54cbb2b32d91fb871936a571a7e67f96",
    "cldr-json/cldr-dates-full/main/en-CA/ca-gregorian.json": "d821b600ef5f47a2e5ce7103e17558b168824b182564f06116b3bfc23b24f85e",
    "cldr-json/cldr-dates-full/main/en-IN/ca-gregorian.json": "5eb5d61e8c535b1211661a75ddf8cbc78c51d0829329ee8fbc38097d3bc33f23",
    "cldr-json/cldr-dates-full/main/es/ca-gregorian.json": "7c71a54a232254006ddf14a5905af158c12d01be979266805f0db54a28b3bcb3",
    "cldr-json/cldr-dates-full/main/fil/ca-gregorian.json": "e9d66621fbaa6739b47086d339e8bf58fbe4622e6b18fb4527d7f74be2af27f5",
    "cldr-json/cldr-dates-full/main/fr/ca-gregorian.json": "8abdc66eaf000f18dd4903aee02287118a05c37fd67c89a7acaa0a61dc98b66d",
    "cldr-json/cldr-dates-full/main/hi/ca-gregorian.json": "0276b7a5905fec5f380bcb22f746081e0240a452a8b6035c802da823a8d0b819",
    "cldr-json/cldr-dates-full/main/id/ca-gregorian.json": "06ac0e047658bf1bd1c479f3a0e73267b90d6ee49af47e46264198e9e0c0118a",
    "cldr-json/cldr-dates-full/main/it/ca-gregorian.json": "c64788c05c0e231ba88212591cef1f96a9e23353bc5352f520b3b0eef2cba9e7",
    "cldr-json/cldr-dates-full/main/ja/ca-gregorian.json": "2b24156ac6cf7a02fa7e8fb680225e07fc6fe3589aa6c95b9cf02a596e237434",
    "cldr-json/cldr-dates-full/main/ko/ca-gregorian.json": "4529762675b680cc82d7facd4412acd1c3d5f734d7b7c05490dbca2c80d8b502",
    "cldr-json/cldr-dates-full/main/nl/ca-gregorian.json": "c8a74a22acdd54791f24e28e49dfb98673134665480e094b0e68fa737f796627",
    "cldr-json/cldr-dates-full/main/pl/ca-gregorian.json": "d9bfd609e1b8f8d8ce773b4b769e24a0fbc664ede12b6b6fd3fd6bd4aeea2fd2",
    "cldr-json/cldr-dates-full/main/pt-PT/ca-gregorian.json": "869a8e2fe919f5f80725ae1c0eb1c87a0b6e53ecc397b6ca4056982262b2708c",
    "cldr-json/cldr-dates-full/main/pt/ca-gregorian.json": "72752f98a7effecabda1bdd6226e34231d343a4f7371792d65290280223d4f4b",
    "cldr-json/cldr-dates-full/main/th/ca-gregorian.json": "3b78cac22c6c03dfbde34e92adfe19ca5a8a6aac12db19fa92ca20e8d387689c",
    "cldr-json/cldr-dates-full/main/tr/ca-gregorian.json": "1e5380cd5fc55f7d99125f2a9f28f5137c882c43585ada14a613f0af5fbc137a",
    "cldr-json/cldr-dates-full/main/vi/ca-gregorian.json": "9507538dab476623d46823658daffaee17fddc114f1ad5ba541701ee59a4d1c5",
    "cldr-json/cldr-dates-full/main/zh-Hant-HK/ca-gregorian.json": "b9f58088e1cf82a232ccb0353079fda0488da3111f4dde04a77a4755894f30a4",
    "cldr-json/cldr-dates-full/main/zh-Hant/ca-gregorian.json": "c387c7751521d62e12d2e395dd1a79b051bdfd47627bb2bfaf7de7594edd1119",
    "cldr-json/cldr-numbers-full/main/ar-BH/currencies.json": "c8594efbecccfbbeeff7633050b178ccd9633a54abbc612776c4b4be923dd49e",
    "cldr-json/cldr-numbers-full/main/ar-BH/numbers.json": "8f30ad19fb75d17ea24cf26da0d4a4c99db6cc7e3d1d67600313f84d02ac8372",
    "cldr-json/cldr-numbers-full/main/ar-KW/currencies.json": "47c02fecda127a6a4efaf46438da61ccb6e959cdad50a4297fc47493769b6c49",
    "cldr-json/cldr-numbers-full/main/ar-KW/numbers.json": "68bdb638c927a6d9422b7ac55fa0db43f80c7e1fd2faf9ee813cf553be342628",
    "cldr-json/cldr-numbers-full/main/ar-OM/currencies.json": "3df7d807c0dca581aad4bcfcd090a6bf9b2575258043dcaee94f58ffb49230d0",
    "cldr-json/cldr-numbers-full/main/ar-OM/numbers.json": "82f7dfe2528fe0d3b0df966b718457777053fd6579f63f8efa2f0dd933c3c300",
    "cldr-json/cldr-numbers-full/main/ar-QA/currencies.json": "c59895713fb959b4eeda8cee602ca90fa93b4b24de9158cf55eb7bfcd3ea87ac",
    "cldr-json/cldr-numbers-full/main/ar-QA/numbers.json": "edfd9c41bed4c57da4e18f9336657afed0f49e38fceab604532ca002928d2c60",
    "cldr-json/cldr-numbers-full/main/de-AT/currencies.json": "d818ae1fa58ffbd31af688c1f52f573763fca68286deee4a74a2d43c9c4efd26",
    "cldr-json/cldr-numbers-full/main/de-AT/numbers.json": "dabf5fbdac0ef929e0e23f84f0ba7e161f76768292c53a104dc78632d037e6ba",
    "cldr-json/cldr-numbers-full/main/de-CH/currencies.json": "bc9840be660a86fef98eb40f16820a69e3e22e10189909a245e9a61ae86e1e82",
    "cldr-json/cldr-numbers-full/main/de-CH/numbers.json": "78cc97217b4db7208562aafb4271b8fe406891cd9541324a5a43950082f9cda5",
    "cldr-json/cldr-numbers-full/main/de/currencies.json": "3789758ee750ddd2a3aa27f6610eae40e5f70cd585b6573ad1e5734f743e5d00",
    "cldr-json/cldr-numbers-full/main/de/numbers.json": "e8ab22c6d7a1ed1f1fc71c4bf0da7ba57a32a46c7ead5ad8e36f40563c18c00f",
    "cldr-json/cldr-numbers-full/main/en-AU/currencies.json": "a7995cc8438fe9c20c9c7b813687b0b44c1a8aad49daeb2dbb24a27735f952f4",
    "cldr-json/cldr-numbers-full/main/en-AU/numbers.json": "1b59c9a17b61f6214dbe0c6cbae4dd26797fe3d07423ab6bcb39b5cc3f81e9af",
    "cldr-json/cldr-numbers-full/main/en-CA/currencies.json": "74db1e8acba57e265ded96ece4124a386cf5f8ced1424163b4af3b43adfea5cc",
    "cldr-json/cldr-numbers-full/main/en-CA/numbers.json": "245835be7c56ec02a617316dcda93ba27b34a332d6db794884f41b3c990550e1",
    "cldr-json/cldr-numbers-full/main/en-IN/currencies.json": "af6048b8fba8a400608f0a8c6f4183bcc249fc3a820ff14975511869cee864f1",
    "cldr-json/cldr-numbers-full/main/en-IN/numbers.json": "599388d3368e9cd97a6834887395cff21d8d4d06ba319b33111c50cae050f71d",
    "cldr-json/cldr-numbers-full/main/es/currencies.json": "9f7e9eea22088036ad7c4a2ae5e9bc4b8b7469be56bd5ce00a1f652a0aa9cfe0",
    "cldr-json/cldr-numbers-full/main/es/numbers.json": "5b4cbfbb9ae7b858ad9f76ffc93a24c91346c2c4c2fcbc5630084929f9f3d635",
    "cldr-json/cldr-numbers-full/main/fil/currencies.json": "fbfb5dce903927bc5efc04373d2b83b17f46a104432bb1c4f1ad53a1d4559afa",
    "cldr-json/cldr-numbers-full/main/fil/numbers.json": "38e144d24e5d941d55149b44a8a7bf9e8c73f70e8b3d1928748796406537a957",
    "cldr-json/cldr-numbers-full/main/fr/currencies.json": "c0445e7d65373794f9a1616c52867e90f790a843769957db064253c37d8f460f",
    "cldr-json/cldr-numbers-full/main/fr/numbers.json": "f18f89da2e35b477626c21577e509583cd7831e651caccef2d82799b5c8c93e8",
    "cldr-json/cldr-numbers-full/main/hi/currencies.json": "a122947d4f8d04084efd330ffedde829f80f8e8fd752d5338d6683115246d9ad",
    "cldr-json/cldr-numbers-full/main/hi/numbers.json": "8aa092c2e983e0c3d9deb5d6f95ed61f0070557a8ac7045e2bba7f93013d0efc",
    "cldr-json/cldr-numbers-full/main/id/currencies.json": "5d42fe4ce23381ef72f285f70b48cca2df0eae3746370208008606e6ebf60fde",
    "cldr-json/cldr-numbers-full/main/id/numbers.json": "f9d04452e21b29203467897286e6d2abc0a653bfa7f9c324a047cbe33075252d",
    "cldr-json/cldr-numbers-full/main/it/currencies.json": "c3d7857a6cb425599d61d7fce4ae5ea5e66bb8c32627d60024f8474ee2abddfb",
    "cldr-json/cldr-numbers-full/main/it/numbers.json": "a0a4e8d32f24807436247bcc1e188e8cb7191bd069e07e9eda0b3973b4692bc2",
    "cldr-json/cldr-numbers-full/main/ja/currencies.json": "b2c7f45398ba1dd45eeae99c06acf4e352b87d9bfb31e8bf543d01dc32181c0c",
    "cldr-json/cldr-numbers-full/main/ja/numbers.json": "5892d4e7a0a6768eb10f4d471c8b15c1642f30eaccf5e44d17bb1ce17f08a376",
    "cldr-json/cldr-numbers-full/main/ko/currencies.json": "365543899b6a2494e3c741ac46fad90c0644ff951547a051cd10c7018020dd26",
    "cldr-json/cldr-numbers-full/main/ko/numbers.json": "2d6014a9d294f011f93524d6c642a1263b4e7f80f490a46dce5ea404800f5edf",
    "cldr-json/cldr-numbers-full/main/nl/currencies.json": "d776e892ca7261e093968a6dd0994a7cbb926e8d0e953c57bfafe85ac29054bc",
    "cldr-json/cldr-numbers-full/main/nl/numbers.json": "13d755dac1f0b9fd314d7cee083ddc530a924d3797978ce4a254c13656ad83b8",
    "cldr-json/cldr-numbers-full/main/pl/currencies.json": "80590fba0b61ff3f6497db169d0b81871413db618767a9248e89a5115ba58ae9",
    "cldr-json/cldr-numbers-full/main/pl/numbers.json": "aebf983ac811e4711fad6c4778cec82fd8c10b0edd476f1d446e50bab6dd4e65",
    "cldr-json/cldr-numbers-full/main/pt-PT/currencies.json": "3b465f58a7851d75a8aedb8f5a3c9487a4c2cfb41a437c429670973e2477df0d",
    "cldr-json/cldr-numbers-full/main/pt-PT/numbers.json": "c6e79037fea5b67f438c518f0e815b945297f812eb96d1b532549367941e8a4d",
    "cldr-json/cldr-numbers-full/main/pt/currencies.json": "56511efcc42adcfb216c7f67c3e2a0b18e34a6aaa537600106b5f1a9a9640974",
    "cldr-json/cldr-numbers-full/main/pt/numbers.json": "a9ffb67f72a8c8d185e0d12100ebe131c9b49115d2b75001fcf7782b7d63afdc",
    "cldr-json/cldr-numbers-full/main/th/currencies.json": "c08ccb063d0f9b32bc2f141d9498df851d8bd063cba7865dc43377013f06bd77",
    "cldr-json/cldr-numbers-full/main/th/numbers.json": "26e45e9e5ef83e01225d927acce57104a76ea4db60b6088ae20251a61ad38f49",
    "cldr-json/cldr-numbers-full/main/tr/currencies.json": "ce420a9f11898173146fa6f89f955bd857a6788a7ec1edf6f5b3ed870950238e",
    "cldr-json/cldr-numbers-full/main/tr/numbers.json": "88d5658ec7e6f1cb6f9056986ceae636b3d4b0cb07199a433074d6d21da3d204",
    "cldr-json/cldr-numbers-full/main/vi/currencies.json": "eb84fa0572840f4ba6aca587788f7c3b2fbfea62f52629fd1c778097401d3ddc",
    "cldr-json/cldr-numbers-full/main/vi/numbers.json": "881c15c0770f6439ecf56c62dd293c7ee8e629ee1ad88296099ff8c1d788946a",
    "cldr-json/cldr-numbers-full/main/zh-Hant-HK/currencies.json": "37584dcb821da0f532b7c007496dfe2a64e2ba6cfa5459507bba530f9f9e4ef3",
    "cldr-json/cldr-numbers-full/main/zh-Hant-HK/numbers.json": "643ffde5cb26a9e65ca315d9d79f777dac3ad1b5aca0bf623cdc1d4b84af0c33",
    "cldr-json/cldr-numbers-full/main/zh-Hant/currencies.json": "e73609919627c7403c470d37b3d30cc8f5f1e6df0da68624756a466768c8b7d8",
    "cldr-json/cldr-numbers-full/main/zh-Hant/numbers.json": "705585a92dd04b04383ada2900f743b70f42bd3928e95294fcc3e747d2bf8a4d",
    "cldr-json/cldr-numbers-full/main/ar-AE/numbers.json": "bc8c53eb0b83f0fd4b782b151efcd4ab2fe398f1527d38332e59c2e10623f760",
    "cldr-json/cldr-numbers-full/main/ar-AE/currencies.json": "1538602cf58b9ce53170197fb456bd4c5f1974cd59bbfda8a16e77254c7596d2",
    "cldr-json/cldr-dates-full/main/ar-AE/ca-gregorian.json": "6ddc94354cca6306abac1daad11c7d1fbfa2c074f40de4ff2a571cb86beb174c",
    "cldr-json/cldr-dates-full/main/ar-EG/ca-gregorian.json": "8faaf5289107366fe78d93bfc6f5999391b39d922fb3927b370c498d416eff31",
    "cldr-json/cldr-dates-full/main/en-GB/ca-gregorian.json": "4fe598c72479e96d52e03868a1427a3238d6295e515616c6c16a385c2ad4b2c3",
    "cldr-json/cldr-dates-full/main/en-MY/ca-gregorian.json": "bb3a62eb2e69332731c322c3ae113f295c8fba1739de9fc82bc404c0638f908f",
    "cldr-json/cldr-dates-full/main/en-SG/ca-gregorian.json": "f2c37bab8651a76173995354fdc39f2976c423eecc513fac86fa0159a645cc1f",
    "cldr-json/cldr-dates-full/main/en/ca-gregorian.json": "af4b5ba655c60273905d86bdd45dae8c75e991ad54878add76cee0b420294f94",
    "cldr-json/cldr-dates-full/main/ms-SG/ca-gregorian.json": "73fe48415ef2e282c67d08aa913ba40fcab90b93cae9b43b1f9df1e9bf5fba2c",
    "cldr-json/cldr-dates-full/main/ms/ca-gregorian.json": "cfd232fab6f585cc41958d35887c887ea76afd86642eeabeb5d88e053197ca73",
    "cldr-json/cldr-dates-full/main/ta-MY/ca-gregorian.json": "79dc40fdf3ea64da8113dbd1b4ee4930ecd346280c2905f7664cc05a33121740",
    "cldr-json/cldr-dates-full/main/ta-SG/ca-gregorian.json": "e7521c62b23243d8f8ba5187a4f8f6f4eeb487f3bfdac6b3c47c72df9b5f2e2a",
    "cldr-json/cldr-dates-full/main/ta/ca-gregorian.json": "91848d5eceb53135b3d02d1a2fdf4c1f19948f805973c08f344910adea5b23e6",
    "cldr-json/cldr-dates-full/main/zh-Hans-MY/ca-gregorian.json": "1a79dee86ada263bb82ca410bb0e6bbef3314a9c2f6db56ae1051cccd811084b",
    "cldr-json/cldr-dates-full/main/zh-Hans-SG/ca-gregorian.json": "dde1ba4c15f6e471b7824b93ef5c3f80f3eef759c97e450a989fb4bfa1eb92a1",
    "cldr-json/cldr-dates-full/main/zh-Hans/ca-gregorian.json": "7851ee245f2a80c76ec11235be44e7310351af3de550bea540d7a79a1973bf5f",
    "cldr-json/cldr-numbers-full/main/ar-EG/currencies.json": "6966a78f1e80cb66498b14d112bf1817befa19f6f7472f1ae4efc65aa723a357",
    "cldr-json/cldr-numbers-full/main/ar-EG/numbers.json": "f8d26f83dc20f94ac59646d5f7428ce34b1c72969460d1f890dd84201bc63da9",
    "cldr-json/cldr-numbers-full/main/en-GB/currencies.json": "e3756982bd3c15d45d0be3b29eca0061e380de7e9a243ac09825b82e166feee3",
    "cldr-json/cldr-numbers-full/main/en-GB/numbers.json": "80b6b41b850aa53b9aed17a4fde9a7084e74e5f618318c4806fe503f0ec624c0",
    "cldr-json/cldr-numbers-full/main/en-MY/currencies.json": "a698dd6f7f4e6bf7e8acda4816a6a41f34dd82a561c7eb2a0bf1e5c923fdf534",
    "cldr-json/cldr-numbers-full/main/en-MY/numbers.json": "b7d64862cedb07f676ea5665b6c3a805f27ac8c14e478f52e77c0f0d57f124c2",
    "cldr-json/cldr-numbers-full/main/en-SG/currencies.json": "67a5c4a19f7eec99c8c41d4f26c421d91043f55093d974c35277380980da789b",
    "cldr-json/cldr-numbers-full/main/en-SG/numbers.json": "91598c6a45195d1a9d0f14d5b1315f6907792e82a9a03b9379910e8397a7a029",
    "cldr-json/cldr-numbers-full/main/en/currencies.json": "50c29c39b6d54444e2e0e72245c22e75ff567d85060da9a531e3590aa4064f66",
    "cldr-json/cldr-numbers-full/main/en/numbers.json": "8312505947caceb68a3d5d61084902ee82abb2d1a7da2e8b81a6926ce8a1940e",
    "cldr-json/cldr-numbers-full/main/ms-SG/currencies.json": "8dda944db0df5e11b1bc5ff392bd171041dc4fa129a56d0fee1255229c095313",
    "cldr-json/cldr-numbers-full/main/ms-SG/numbers.json": "7a472c379a2923ef6a1ef0dfef5fb945db5d31ebe9a1e6a64e088f8c94d36993",
    "cldr-json/cldr-numbers-full/main/ms/currencies.json": "64f61b9b95371c4b34816e1162ac2785b80c083d17f46ec52c7e8671dc11ade5",
    "cldr-json/cldr-numbers-full/main/ms/numbers.json": "1da76a30872758efd7841c07f5c5e5c9b0b2b578ce6e7a9bd60945787a8e8d90",
    "cldr-json/cldr-numbers-full/main/ta-MY/currencies.json": "36fa7c57e68af1837a73f46a6472dac2d5c445257a16e62204d417b06c476f29",
    "cldr-json/cldr-numbers-full/main/ta-MY/numbers.json": "4813790840c2d8658fabe72165240bcec33edcef53d4f67fdaede058274585fb",
    "cldr-json/cldr-numbers-full/main/ta-SG/currencies.json": "fea34cc254f1df5435d3680f664db05ea59d398bb1e3bc76666b022ed5e5a749",
    "cldr-json/cldr-numbers-full/main/ta-SG/numbers.json": "2e617f2f6d1072dff3f131478a2b0dbc20b25d6fd98033c1871182a0ff8778dd",
    "cldr-json/cldr-numbers-full/main/ta/currencies.json": "b2bde63d5123893218bbd623adfbdaf4ef855f53b41488e8b2c8df779bb6d1b7",
    "cldr-json/cldr-numbers-full/main/ta/numbers.json": "21bb965e868ec3c25223a884884a493605c6bdcf71005165b9d89b5d09935148",
    "cldr-json/cldr-numbers-full/main/zh-Hans-MY/currencies.json": "91ac199e946434236f885a6285f75cc2da4d7d46e8077bc5cf6e6d8617692ec0",
    "cldr-json/cldr-numbers-full/main/zh-Hans-MY/numbers.json": "640811d86c877d0790296a1dd139a59412fed19b7be3c4e0d58887564627723b",
    "cldr-json/cldr-numbers-full/main/zh-Hans-SG/currencies.json": "972eec5e723181bb1a6fcf8e3cd92c108849cee7725a7e662958e9fcd2429251",
    "cldr-json/cldr-numbers-full/main/zh-Hans-SG/numbers.json": "f3d35a83ab3ca183445932295e258de8bde9a2159447b0350881dff602a48c77",
    "cldr-json/cldr-numbers-full/main/zh-Hans/currencies.json": "ffb64c7d141fe5a8eec793c7f637cc5b61ab42b989cd0586b1f196b711f3f6cc",
    "cldr-json/cldr-numbers-full/main/zh-Hans/numbers.json": "1bfb6ab28dc0dd14fbc9111be75a283f7d383b85913e6a7da9a3102c54e7645d",
}

# Mapping: emitted tag -> (CLDR main dir, region code, plural language key, RTL)
LOCALE_SPECS: list[tuple[str, str, str, str, bool]] = [
    ("en-US", "en", "US", "en", False),
    ("en-MY", "en-MY", "MY", "en", False),
    ("en-SG", "en-SG", "SG", "en", False),
    ("en-GB", "en-GB", "GB", "en", False),
    ("ms-MY", "ms", "MY", "ms", False),
    ("ms-SG", "ms-SG", "SG", "ms", False),
    ("zh-Hans-CN", "zh-Hans", "CN", "zh", False),
    ("zh-Hans-SG", "zh-Hans-SG", "SG", "zh", False),
    ("zh-Hans-MY", "zh-Hans-MY", "MY", "zh", False),
    ("ta-IN", "ta", "IN", "ta", False),
    ("ta-MY", "ta-MY", "MY", "ta", False),
    ("ta-SG", "ta-SG", "SG", "ta", False),
    ("ar-EG", "ar-EG", "EG", "ar", True),
    ("ar-SA", "ar-SA", "SA", "ar", True),
    ("ar-AE", "ar-AE", "AE", "ar", True),
    ("de-DE", "de", "DE", "de", False),
    ("de-AT", "de-AT", "AT", "de", False),
    ("de-CH", "de-CH", "CH", "de", False),
    ("fr-FR", "fr", "FR", "fr", False),
    ("es-ES", "es", "ES", "es", False),
    ("it-IT", "it", "IT", "it", False),
    ("nl-NL", "nl", "NL", "nl", False),
    ("pt-BR", "pt", "BR", "pt", False),
    ("pt-PT", "pt-PT", "PT", "pt", False),
    ("pl-PL", "pl", "PL", "pl", False),
    ("tr-TR", "tr", "TR", "tr", False),
    ("id-ID", "id", "ID", "id", False),
    ("th-TH", "th", "TH", "th", False),
    ("vi-VN", "vi", "VN", "vi", False),
    ("fil-PH", "fil", "PH", "fil", False),
    ("hi-IN", "hi", "IN", "hi", False),
    ("en-IN", "en-IN", "IN", "en", False),
    ("en-AU", "en-AU", "AU", "en", False),
    ("en-CA", "en-CA", "CA", "en", False),
    ("ja-JP", "ja", "JP", "ja", False),
    ("ko-KR", "ko", "KR", "ko", False),
    ("zh-Hant-TW", "zh-Hant", "TW", "zh", False),
    ("zh-Hant-HK", "zh-Hant-HK", "HK", "zh", False),
    ("ar-QA", "ar-QA", "QA", "ar", True),
    ("ar-KW", "ar-KW", "KW", "ar", True),
    ("ar-BH", "ar-BH", "BH", "ar", True),
    ("ar-OM", "ar-OM", "OM", "ar", True),
]

LIKELY_KEYS = ["ar", "en", "ms", "ta", "zh"]
DISAMBIGUATED_CODES = ["MYR", "SGD", "USD", "GBP", "INR", "CNY", "EGP", "JPY", "EUR"]

DATE_TOKENS = {
    "y": "{y}", "yy": "{yy}",
    "M": "{m}", "MM": "{mm}", "MMM": "{mmm}", "MMMM": "{mmmm}",
    "d": "{d}", "dd": "{dd}",
}
TIME_TOKENS = {
    "HH": "{HH}", "H": "{HH}", "h": "{h}", "hh": "{h}", "K": "{h}",
    "mm": "{MM}", "a": "{ampm}", "B": "{ampm}",
}


def rs_str(s: str) -> str:
    return json.dumps(s, ensure_ascii=False)


def ensure_file(cldr_dir: Path, rel: str, fetch: bool) -> Path:
    path = cldr_dir / rel
    url = ISO4217_URL if rel == ISO4217_REL else f"{CLDR_BASE_URL}/{rel}"
    expected = ISO4217_SHA256 if rel == ISO4217_REL else PINNED_SHA256[rel]
    if not path.exists():
        if not fetch:
            raise SystemExit(f"missing input file: {path} (pass --fetch to download)")
        path.parent.mkdir(parents=True, exist_ok=True)
        req = urllib.request.Request(url, headers={"User-Agent": "zenith-intl-gen"})
        with urllib.request.urlopen(req, timeout=30) as resp:
            path.write_bytes(resp.read())
    actual = hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != expected:
        raise SystemExit(f"SHA-256 mismatch for {rel}: expected {expected}, got {actual}")
    return path


def load_iso4217_minor_units(cldr_dir: Path, fetch: bool) -> tuple[str, list[tuple[str, int]]]:
    xml_path = ensure_file(cldr_dir, ISO4217_REL, fetch)
    root = ET.fromstring(xml_path.read_bytes())
    published = root.attrib.get("Pblshd", "")
    units: dict[str, int] = {}
    for ctry in root.findall(".//CcyNtry"):
        ccy = ctry.findtext("Ccy")
        mu = ctry.findtext("CcyMnrUnts")
        if not ccy or not mu or mu == "N.A.":
            continue
        val = int(mu)
        if ccy in units and units[ccy] != val:
            raise SystemExit(f"conflicting ISO 4217 minor units for {ccy}: {units[ccy]} vs {val}")
        units[ccy] = val
    all_units = sorted((code, d) for code, d in units.items())
    return published, all_units


def locale_currency_symbols(
    curr_map: dict,
    legal_tender: set[str],
    target_codes: list[str],
) -> list[tuple[str, str]]:
    """Compute per-locale unambiguous currency labels:
    1. If legal tender in the locale's region: use the locale's plain symbol.
    2. Otherwise: use the locale's standard symbol ONLY if unique among ALL
       currencies in this locale's currencies.json; else fall back to ISO code.
    """
    std_symbols = {
        code: entry.get("symbol", code)
        for code, entry in curr_map.items()
        if isinstance(entry, dict)
    }
    counts = Counter(std_symbols.values())
    out: list[tuple[str, str]] = []
    for code in sorted(target_codes):
        if code not in curr_map:
            out.append((code, code))
            continue
        sym = std_symbols[code]
        if code in legal_tender:
            out.append((code, sym))
        elif counts[sym] == 1:
            out.append((code, sym))
        else:
            out.append((code, code))
    return out


def legal_tender_for_region(currency_data: dict, region: str) -> set[str]:
    out: set[str] = set()
    for item in currency_data["supplemental"]["currencyData"]["region"][region]:
        for code, info in item.items():
            if info.get("_tender") == "false" or "_to" in info:
                continue
            out.add(code)
    return out


def load_json(cldr_dir: Path, rel: str, fetch: bool) -> dict:
    return json.loads(ensure_file(cldr_dir, rel, fetch).read_text(encoding="utf-8"))


def translate_pattern(pattern: str, token_map: dict[str, str], label: str) -> str:
    """Strictly convert a CLDR date/time pattern into our small placeholder form.
    Raises SystemExit on ANY unsupported pattern letter (never simplifies silently).
    """
    out: list[str] = []
    i = 0
    n = len(pattern)
    while i < n:
        ch = pattern[i]
        if ch == "'":
            # Quoted literal in CLDR pattern; '' escapes a literal single quote.
            i += 1
            if i < n and pattern[i] == "'":
                out.append("'")
                i += 1
                continue
            while i < n:
                if pattern[i] == "'":
                    if i + 1 < n and pattern[i + 1] == "'":
                        out.append("'")
                        i += 2
                        continue
                    i += 1
                    break
                out.append(pattern[i])
                i += 1
        elif ch.isascii() and ch.isalpha():
            j = i
            while j < n and pattern[j] == ch:
                j += 1
            run = pattern[i:j]
            if run not in token_map:
                raise SystemExit(f"unsupported CLDR pattern token {run!r} in {label}: {pattern!r}")
            out.append(token_map[run])
            i = j
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def parse_grouping(pattern: str) -> tuple[int, int]:
    """Derive (primary_group, secondary_group) from a CLDR decimal pattern."""
    pos = pattern.split(";", 1)[0].split(".", 1)[0]
    if "," not in pos:
        return (0, 0)
    groups = pos.split(",")
    primary = len(groups[-1])
    secondary = len(groups[-2]) if len(groups) >= 3 else primary
    return (primary, secondary)


def parse_plural_rule(expr: str) -> list[list[dict]]:
    """Parse CLDR cardinal plural expression (stripping @integer/@decimal examples)
    into pure data: list of OR-groups, each a list of AND-relations.
    """
    body = expr.split("@", 1)[0].strip()
    if not body:
        return []
    or_groups: list[list[dict]] = []
    for or_part in body.split(" or "):
        rels: list[dict] = []
        drop_group = False
        for and_part in or_part.split(" and "):
            m = re.fullmatch(
                r"\s*([nivwfte])\s*(?:%\s*(\d+)\s*)?(=|!=)\s*([0-9.,~ ]+)\s*",
                and_part.strip(),
            )
            if not m:
                raise SystemExit(f"unsupported CLDR plural clause: {and_part!r} in {expr!r}")
            op, mod, cmp_op, rhs = m.groups()
            ranges: list[tuple[int, int]] = []
            for item in rhs.split(","):
                item = item.strip()
                if ".." in item:
                    lo, hi = item.split("..", 1)
                    ranges.append((int(lo), int(hi)))
                else:
                    val = int(item)
                    ranges.append((val, val))
            # Non-compact formatting always has compact exponent e == 0.
            if op == "e":
                in_range = any(lo <= 0 <= hi for lo, hi in ranges)
                ok = (not in_range) if cmp_op == "!=" else in_range
                if not ok:
                    drop_group = True
                    break
                continue
            rels.append({
                "operand": op.upper(),
                "modulo": int(mod) if mod else 0,
                "negated": cmp_op == "!=",
                "ranges": ranges,
            })
        if not drop_group and rels:
            or_groups.append(rels)
    return or_groups


def native_currency_for_region(currency_data: dict, region: str) -> str:
    entries = currency_data["supplemental"]["currencyData"]["region"][region]
    for item in entries:
        for code, info in item.items():
            if info.get("_tender") == "false":
                continue
            if "_to" not in info:
                return code
    raise SystemExit(f"no active tender currency found for region {region}")


def parse_currency_half(raw_pat: str) -> str:
    """Convert one CLDR currency pattern half (pos or neg) into a template
    using {s} (symbol), {n} (unsigned number), and {m} (minus sign).
    Errors on unsupported placeholders."""
    out = []
    i = 0
    saw_num = False
    while i < len(raw_pat):
        ch = raw_pat[i]
        if ch == "¤":
            out.append("{s}")
            i += 1
        elif ch == "-":
            out.append("{m}")
            i += 1
        elif ch in "#,.0":
            if not saw_num:
                out.append("{n}")
                saw_num = True
            while i < len(raw_pat) and raw_pat[i] in "#,.0":
                i += 1
        else:
            out.append(ch)
            i += 1
    res = "".join(out)
    if "{s}" not in res or "{n}" not in res:
        raise SystemExit(f"unsupported CLDR currency pattern: {raw_pat!r}")
    return res


def split_currency_pattern(raw_pat: str) -> tuple[str, str]:
    if ";" in raw_pat:
        pos_raw, neg_raw = raw_pat.split(";", 1)
        return parse_currency_half(pos_raw), parse_currency_half(neg_raw)
    pos = parse_currency_half(raw_pat)
    return pos, f"{{m}}{pos}"


def emit_rust(cldr_dir: Path, fetch: bool) -> str:
    ensure_file(cldr_dir, "LICENSE", fetch)
    likely_raw = load_json(cldr_dir, "cldr-json/cldr-core/supplemental/likelySubtags.json", fetch)[
        "supplemental"
    ]["likelySubtags"]
    currency_data = load_json(cldr_dir, "cldr-json/cldr-core/supplemental/currencyData.json", fetch)
    plurals_raw = load_json(cldr_dir, "cldr-json/cldr-core/supplemental/plurals.json", fetch)[
        "supplemental"
    ]["plurals-type-cardinal"]

    # Official SIX ISO 4217 minor units (used to READ amount_minor & default display).
    iso_published, iso_non_two = load_iso4217_minor_units(cldr_dir, fetch)

    # Separate CLDR display digits (optional short display only; never used to read amount_minor).
    fractions = currency_data["supplemental"]["currencyData"]["fractions"]
    cldr_non_two_display: list[tuple[str, int]] = []
    for code, info in sorted(fractions.items()):
        if code == "DEFAULT":
            continue
        digits = int(info["_digits"])
        if digits != 2:
            cldr_non_two_display.append((code, digits))

    lines = [
        "// GENERATED by scripts/generate_cldr.py — DO NOT EDIT BY HAND.",
        f"// CLDR version: {CLDR_VERSION} ({CLDR_SOURCE})",
        f"// ISO 4217 List One published: {iso_published} ({ISO4217_URL})",
        f"// Generated: {GENERATED_DATE}",
        "// License: Unicode-3.0 (see CLDR-LICENSE.txt)",
        "",
        "use crate::{LocaleData, Operand, PluralCase, PluralCategory, PluralRelation};",
        "",
        f"pub const CLDR_VERSION: &str = {rs_str(CLDR_VERSION)};",
        f"pub const CLDR_SOURCE: &str = {rs_str(CLDR_SOURCE)};",
        f"pub const ISO4217_PUBLISHED: &str = {rs_str(iso_published)};",
        f"pub const GENERATED_DATE: &str = {rs_str(GENERATED_DATE)};",
        "",
        "pub const LIKELY_SUBTAGS: &[(&str, &str)] = &[",
    ]
    known_tags = {spec[0] for spec in LOCALE_SPECS}
    for k in sorted(LIKELY_KEYS):
        full = likely_raw[k]
        target = full
        if target not in known_tags:
            parts = full.split("-")
            if len(parts) == 3 and f"{parts[0]}-{parts[2]}" in known_tags:
                target = f"{parts[0]}-{parts[2]}"
        lines.append(f"    ({rs_str(k)}, {rs_str(target)}),")
    lines += [
        "];",
        "",
        "/// Complete official SIX ISO 4217 List One minor units (all active currencies).",
        "/// Used to READ `amount_minor` and validate currency codes (unknown -> error).",
        "pub const ISO_MINOR_UNITS: &[(&str, u8)] = &[",
    ]
    for code, digits in iso_non_two:
        lines.append(f"    ({rs_str(code)}, {digits}),")
    lines += [
        "];",
        "",
        "/// CLDR display digits (optional short display only; NEVER used to read `amount_minor`).",
        "pub const CLDR_DISPLAY_DIGITS: &[(&str, u8)] = &[",
    ]
    for code, digits in cldr_non_two_display:
        lines.append(f"    ({rs_str(code)}, {digits}),")
    lines += ["];", ""]

    # Emit pure-data plural rule tables for each unique plural language key.
    plural_keys = sorted({spec[3] for spec in LOCALE_SPECS})
    cat_order = ["zero", "one", "two", "few", "many", "other"]
    for pk in plural_keys:
        raw_map = plurals_raw[pk]
        const_name = f"PLURAL_{pk.upper()}"
        lines.append(f"const {const_name}: &[PluralCase] = &[")
        for cat in cat_order:
            key = f"pluralRule-count-{cat}"
            if key not in raw_map:
                continue
            or_groups = parse_plural_rule(raw_map[key])
            cat_variant = cat.capitalize()
            if not or_groups:
                lines.append(f"    PluralCase {{ category: PluralCategory::{cat_variant}, or_groups: &[] }},")
                continue
            group_strs: list[str] = []
            for grp in or_groups:
                rel_strs: list[str] = []
                for rel in grp:
                    rngs = ", ".join(f"({lo}, {hi})" for lo, hi in rel["ranges"])
                    rel_strs.append(
                        f"PluralRelation {{ operand: Operand::{rel['operand']}, modulo: {rel['modulo']}, negated: {'true' if rel['negated'] else 'false'}, ranges: &[{rngs}] }}"
                    )
                group_strs.append(f"&[{', '.join(rel_strs)}]")
            lines.append(
                f"    PluralCase {{ category: PluralCategory::{cat_variant}, or_groups: &[{', '.join(group_strs)}] }},"
            )
        lines += ["];", ""]

    lines.append("pub const LOCALES: &[LocaleData] = &[")
    for tag, cldr_dir_name, region, pk, rtl in LOCALE_SPECS:
        nums = load_json(
            cldr_dir, f"cldr-json/cldr-numbers-full/main/{cldr_dir_name}/numbers.json", fetch
        )["main"][cldr_dir_name]["numbers"]
        curr = load_json(
            cldr_dir, f"cldr-json/cldr-numbers-full/main/{cldr_dir_name}/currencies.json", fetch
        )["main"][cldr_dir_name]["numbers"]["currencies"]
        greg = load_json(
            cldr_dir, f"cldr-json/cldr-dates-full/main/{cldr_dir_name}/ca-gregorian.json", fetch
        )["main"][cldr_dir_name]["dates"]["calendars"]["gregorian"]

        sym = nums["symbols-numberSystem-latn"]
        dec_pat = nums["decimalFormats-numberSystem-latn"]["standard"]
        primary, secondary = parse_grouping(dec_pat)
        pct_pat = nums["percentFormats-numberSystem-latn"]["standard"]
        if not pct_pat.endswith("%") and not pct_pat.startswith("%"):
            raise SystemExit(f"unsupported percent pattern in {tag}: {pct_pat!r}")
        if pct_pat.startswith("%"):
            # Split prefix up to the first digit placeholder (`#` or `0`).
            first_digit = min(
                (i for i, c in enumerate(pct_pat) if c in "#0"), default=len(pct_pat)
            )
            pct_prefix = pct_pat[:first_digit].replace("%", sym["percentSign"])
            pct_suffix = ""
        else:
            last_digit = max(
                (i for i, c in enumerate(pct_pat) if c in "#0"), default=-1
            )
            pct_prefix = ""
            pct_suffix = pct_pat[last_digit + 1 :].replace("%", sym["percentSign"])

        legal_tender = legal_tender_for_region(currency_data, region)
        native_curr = native_currency_for_region(currency_data, region)
        sym_entries = locale_currency_symbols(curr, legal_tender, DISAMBIGUATED_CODES)
        native_sym = dict(sym_entries).get(native_curr, curr.get(native_curr, {}).get("symbol", native_curr))
        sym_rs = ", ".join(f"({rs_str(c)}, {rs_str(s)})" for c, s in sym_entries)

        m_short = greg["months"]["format"]["abbreviated"]
        m_long = greg["months"]["format"]["wide"]
        ms = ", ".join(rs_str(m_short[str(i)]) for i in range(1, 13))
        ml = ", ".join(rs_str(m_long[str(i)]) for i in range(1, 13))

        df = greg["dateFormats"]
        tf = greg["timeFormats"]
        day_periods = greg["dayPeriods"]["format"]["abbreviated"]
        date_tokens = dict(DATE_TOKENS)
        era_ad = greg.get("eras", {}).get("eraAbbr", {}).get("1", "")
        if era_ad:
            date_tokens["G"] = era_ad
        d_short = translate_pattern(df["short"], date_tokens, f"{tag} dateFormats.short")
        d_medium = translate_pattern(df["medium"], date_tokens, f"{tag} dateFormats.medium")
        d_long = translate_pattern(df["long"], date_tokens, f"{tag} dateFormats.long")
        t12_src = tf["short"]
        if "h" not in t12_src:
            t12_src = greg["dateTimeFormats"]["availableFormats"]["hm"]
        t_12h = translate_pattern(t12_src, TIME_TOKENS, f"{tag} time_12h")
        t_24h = "{HH}:{MM}"

        default_ns = nums.get("defaultNumberingSystem", "latn")
        lines += [
            "    LocaleData {",
            f"        tag: {rs_str(tag)},",
            f"        rtl: {'true' if rtl else 'false'},",
            f"        default_native_digits: {'true' if default_ns == 'arab' else 'false'},",
            f"        decimal_sep: {rs_str(sym['decimal'])},",
            f"        group_sep: {rs_str(sym['group'])},",
            f"        minus_sign: {rs_str(sym.get('minusSign', '-'))},",
            f"        primary_group: {primary},",
            f"        secondary_group: {secondary},",
            f"        percent_prefix: {rs_str(pct_prefix)},",
            f"        percent_suffix: {rs_str(pct_suffix)},",
            f"        native_currency: {rs_str(native_curr)},",
            f"        native_symbol: {rs_str(native_sym)},",
            f"        currency_std_pos: {rs_str(split_currency_pattern(nums['currencyFormats-numberSystem-latn']['standard'])[0])},",
            f"        currency_std_neg: {rs_str(split_currency_pattern(nums['currencyFormats-numberSystem-latn']['standard'])[1])},",
            f"        currency_acct_pos: {rs_str(split_currency_pattern(nums['currencyFormats-numberSystem-latn']['accounting'])[0])},",
            f"        currency_acct_neg: {rs_str(split_currency_pattern(nums['currencyFormats-numberSystem-latn']['accounting'])[1])},",
            f"        currency_symbols: &[{sym_rs}],",
            f"        months_short: [{ms}],",
            f"        months_long: [{ml}],",
            f"        date_short: {rs_str(d_short)},",
            f"        date_medium: {rs_str(d_medium)},",
            f"        date_long: {rs_str(d_long)},",
            f"        time_24h: {rs_str(t_24h)},",
            f"        time_12h: {rs_str(t_12h)},",
            f"        am: {rs_str(day_periods['am'])},",
            f"        pm: {rs_str(day_periods['pm'])},",
            f"        plural_rules: PLURAL_{pk.upper()},",
            "    },",
        ]
    lines += ["];", ""]
    return "\n".join(lines)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--cldr-dir", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()

    generated = emit_rust(args.cldr_dir, args.fetch)
    if args.check:
        existing = args.out.read_text(encoding="utf-8") if args.out.exists() else ""
        if existing != generated:
            diff = difflib.unified_diff(
                existing.splitlines(keepends=True),
                generated.splitlines(keepends=True),
                fromfile=str(args.out),
                tofile="generated",
            )
            sys.stderr.writelines(diff)
            raise SystemExit(1)
        print(f"OK: {args.out} matches CLDR {CLDR_VERSION}")
        return
    args.out.write_text(generated, encoding="utf-8")
    print(f"Wrote {args.out} ({len(generated.encode('utf-8'))} B) from CLDR {CLDR_VERSION}")


if __name__ == "__main__":
    main()
