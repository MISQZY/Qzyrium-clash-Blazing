package com.qzyrium.vpn.core

import kotlinx.serialization.json.Json

/**
 * Shared Kotlinx Serialization JSON configurations used across Android modules.
 */
object JsonFormats {
    val Default: Json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    val Pretty: Json = Json {
        prettyPrint = true
        ignoreUnknownKeys = true
        encodeDefaults = true
    }
}
