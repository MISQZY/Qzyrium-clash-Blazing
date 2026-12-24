package com.qzyrium.vpn

import com.qzyrium.vpn.vpn.VpnProtectServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class VpnProtectServerPoolTest {

    @Test
    fun workerPoolExecutesFourTasksConcurrentlyAndAllowsIdleTimeout() {
        val pool = VpnProtectServer.createWorkerPool()
        try {
            assertEquals(4, pool.corePoolSize)
            assertEquals(4, pool.maximumPoolSize)
            assertTrue(pool.allowsCoreThreadTimeOut())

            val allStarted = CountDownLatch(4)
            val release = CountDownLatch(1)
            repeat(4) {
                pool.execute {
                    allStarted.countDown()
                    release.await(5, TimeUnit.SECONDS)
                }
            }
            assertTrue(
                "Expected all 4 protect workers to run concurrently (not serialized on 1 thread)",
                allStarted.await(3, TimeUnit.SECONDS),
            )
            release.countDown()
        } finally {
            pool.shutdownNow()
        }
    }
}
