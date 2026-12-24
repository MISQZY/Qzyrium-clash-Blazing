package com.qzyrium.vpn.core

import java.util.Locale

data class ProfileAutoTestSummary(
    val autoGroupCount: Int = 0,
    val candidateCount: Int = 0,
    val minIntervalSec: Int? = null,
)

/**
 * Inspects rendered Clash YAML for anonymized AUTO-group metadata (group count, candidate count,
 * and minimum check interval) without extracting or retaining node names, servers, or secrets.
 */
object ProfileAutoTestInspector {
    private val AUTO_TYPES = setOf("url-test", "fallback", "load-balance", "smart")

    fun inspectRenderedYaml(renderedYaml: String): ProfileAutoTestSummary {
        if (renderedYaml.isBlank()) return ProfileAutoTestSummary()
        var inProxyGroups = false
        var itemIndent = -1
        var itemLines = mutableListOf<String>()

        var autoGroupCount = 0
        var candidateCount = 0
        var minIntervalSec: Int? = null

        fun flushItem() {
            if (itemLines.isEmpty()) return
            var groupType: String? = null
            var intervalSec: Int? = null
            var inProxiesBlock = false
            var proxiesKeyIndent = -1
            var proxiesCount = 0

            for (raw in itemLines) {
                val trimmed = raw.trim()
                if (trimmed.isEmpty() || trimmed.startsWith("#")) continue
                val indent = raw.indexOfFirst { !it.isWhitespace() }.coerceAtLeast(0)
                val body = if (trimmed.startsWith("- ") && (inProxiesBlock && indent > proxiesKeyIndent)) {
                    proxiesCount++
                    continue
                } else {
                    if (inProxiesBlock && indent <= proxiesKeyIndent) {
                        inProxiesBlock = false
                    }
                    if (trimmed.startsWith("-") && indent <= itemIndent) {
                        trimmed.removePrefix("-").trim()
                    } else {
                        trimmed
                    }
                }

                when {
                    body.startsWith("type:") -> {
                        groupType = body.substringAfter(':').trim().trim('"', '\'').lowercase(Locale.US)
                    }
                    body.startsWith("interval:") -> {
                        intervalSec = body.substringAfter(':').trim().trim('"', '\'').toIntOrNull()
                    }
                    body.startsWith("proxies:") -> {
                        val rest = body.substringAfter(':').trim()
                        if (rest.startsWith("[") && rest.endsWith("]")) {
                            val inside = rest.substring(1, rest.length - 1).trim()
                            proxiesCount = if (inside.isEmpty()) {
                                0
                            } else {
                                countFlowListItems(inside)
                            }
                            inProxiesBlock = false
                        } else if (rest.isEmpty()) {
                            inProxiesBlock = true
                            proxiesKeyIndent = indent
                        }
                    }
                }
            }

            if (groupType != null && groupType in AUTO_TYPES) {
                autoGroupCount++
                candidateCount += proxiesCount
                if (intervalSec != null && intervalSec > 0) {
                    minIntervalSec = if (minIntervalSec == null) intervalSec else minOf(minIntervalSec!!, intervalSec)
                }
            }
            itemLines = mutableListOf()
            itemIndent = -1
        }

        for (rawLine in renderedYaml.lineSequence()) {
            val trimmed = rawLine.trim()
            if (trimmed.isEmpty() || trimmed.startsWith("#")) {
                if (inProxyGroups && itemLines.isNotEmpty()) itemLines.add(rawLine)
                continue
            }
            val indent = rawLine.indexOfFirst { !it.isWhitespace() }.coerceAtLeast(0)
            if (indent == 0) {
                if (inProxyGroups) flushItem()
                inProxyGroups = trimmed.startsWith("proxy-groups:")
                continue
            }
            if (!inProxyGroups) continue
            if (trimmed.startsWith("-") && (itemIndent == -1 || indent <= itemIndent)) {
                flushItem()
                itemIndent = indent
                itemLines.add(rawLine)
            } else if (itemLines.isNotEmpty()) {
                itemLines.add(rawLine)
            }
        }
        if (inProxyGroups) flushItem()

        return ProfileAutoTestSummary(
            autoGroupCount = autoGroupCount,
            candidateCount = candidateCount,
            minIntervalSec = minIntervalSec,
        )
    }

    private fun countFlowListItems(inside: String): Int {
        var count = 0
        var inSingle = false
        var inDouble = false
        var hasToken = false
        var prevEscape = false
        for (ch in inside) {
            if (prevEscape) {
                prevEscape = false
                hasToken = true
                continue
            }
            when {
                ch == '\\' && inDouble -> prevEscape = true
                ch == '\'' && !inDouble -> {
                    inSingle = !inSingle
                    hasToken = true
                }
                ch == '"' && !inSingle -> {
                    inDouble = !inDouble
                    hasToken = true
                }
                ch == ',' && !inSingle && !inDouble -> {
                    if (hasToken) count++
                    hasToken = false
                }
                !ch.isWhitespace() -> hasToken = true
            }
        }
        if (hasToken) count++
        return count
    }
}
