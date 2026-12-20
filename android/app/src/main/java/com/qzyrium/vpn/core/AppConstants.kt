package com.qzyrium.vpn.core

/**
 * Single source of truth for network ports, TUN interface addresses, notification channel,
 * size limits, and default endpoint URLs shared across Android modules.
 */
object AppConstants {
    const val DEFAULT_MIXED_PORT: Int = 7895
    const val DEFAULT_CONTROLLER_PORT: Int = 9095

    const val TUN_MTU: Int = 8500
    const val TUN_IPV4_ADDRESS: String = "198.18.0.1"
    const val TUN_IPV4_DNS: String = "198.18.0.2"
    const val TUN_IPV6_ADDRESS: String = "fdfe:dcba:9876::1"

    const val VPN_NOTIFICATION_CHANNEL_ID: String = "qzyrium_vpn_status"

    const val MAX_BACKUP_IMPORT_BYTES: Int = 20 * 1024 * 1024
    const val MAX_THEME_IMPORT_BYTES: Int = 256 * 1024
    const val MAX_LOG_RING_ENTRIES: Int = 250

    const val DEFAULT_DELAY_TEST_URL: String = "https://www.gstatic.com/generate_204"
    const val DEFAULT_SUBSCRIPTION_USER_AGENT: String = "clash.meta/qzyrium"
    const val DEFAULT_GEOIP_LOOKUP_URL: String = "https://ipwho.is/"
}
