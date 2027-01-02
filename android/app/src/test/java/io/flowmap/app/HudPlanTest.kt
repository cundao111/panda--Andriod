package io.flowmap.app

import org.junit.Assert.*
import org.junit.Test
class HudPlanTest {
    @Test fun roiHandlesReverseDragsAndScaling(){
        val r=HudBox.region(1.2f,.75f,.5f,.25f)
        assertArrayEquals(intArrayOf(960,270,1920,810),HudBox.pixels(r,1920,1080))
        assertArrayEquals(intArrayOf(640,180,1280,540),HudBox.pixels(r,1280,720))
        assertEquals(1920 to 864,HudBox.scaled(2400,1080))
        assertEquals(864 to 1920,HudBox.scaled(1080,2400))
        assertTrue(runCatching{HudBox.pixels(r,8,8)}.isFailure)
        assertTrue(runCatching{HudBox.region(0f,1f,0f,1f)}.isFailure)
    }
    @Test fun requireTwoMatchingFramesBeforeSwitching(){
        val p=HudPlan(1500)
        assertEquals(185L,p.update(10,1,180))
        assertNull(p.update(10,1,40))
        assertNull(p.decide("a",1,220))
        assertEquals("",p.decide("b",2,280))
        assertEquals(240L,p.update(10,2,0))
        assertNull(p.decide("a",1,1800))
        assertEquals("a",p.decide("a",1,1870))
        assertEquals(1500L,p.update(10,3,0))
        assertEquals("a",p.decide("a",1,3400))
        assertEquals(120L,p.update(10,5,115))
        assertNull(p.decide("b",2,3650))
        assertEquals("",p.decide("b",2,4080))
        assertEquals("",p.decide("",0,6000))
    }
    @Test fun manualPauseAndSessionChangeCancelPendingConfirmation(){
        val p=HudPlan(1500)
        p.update(5,11,0)
        assertNull(p.decide("a",1,0))
        p.reset()
        assertEquals(0L,p.session)
        p.update(7,11,0)
        assertNull(p.decide("a",1,60))
        p.update(7,12,180)
        assertNull(p.decide("a",1,100))
        assertEquals("",p.decide("a",2,170))
    }
    @Test fun keyStormDoesNotQueueFrames(){
        val p=HudPlan(1500)
        for(r in 1L..100000L){
            assertEquals(185L,p.update(1,r,180))
            assertNull(p.update(1,r,30))
            assertNull(p.decide("a",1,r))
        }
        assertEquals("a",p.decide("a",1,100060))
        assertEquals(1500L,p.update(1,100001,0))
    }
    @Test fun stableResultsSlowDownButKeyEdgesAreImmediate(){
        val p=HudPlan(1500)
        p.update(1,2,0)
        assertNull(p.decide("a",1,100))
        assertFalse(p.fresh(125))
        assertTrue(p.fresh(132))
        assertEquals("a",p.decide("a",1,136))
        var now=136L
        for(rev in 3L..30002L){
            val delay=requireNotNull(p.update(1,rev,0))
            assertEquals(if(rev<5)1500L else 1900L,delay)
            now+=delay+30
            assertEquals("a",p.decide("a",1,now))
        }
        assertEquals(80L,p.update(1,30004,75))
        assertNull(p.decide("a",1,now+100))
        p.discardCandidate()
        assertNull(p.decide("a",1,now+150))
        assertEquals("",p.decide("",0,now+200))
    }
    @Test fun prolongedUnknownBacksOffAndNeverReusesOldConfirmation(){
        val p=HudPlan(1500)
        p.update(1,1,0)
        for(rev in 2L..10001L){
            assertEquals("",p.decide("",0,rev*3000))
            val delay=p.update(1,rev,0)
            assertEquals(when(rev){2L->240L;3L,4L->1500L;else->3000L},delay)
        }
        assertEquals(5L,p.update(1,10003,0))
        assertNull(p.decide("b",2,40000000))
        assertEquals("b",p.decide("b",2,40000040))
        p.update(1,10004,0)
        assertNull(p.decide("b",2,40003000))
    }
    @Test fun boundedDiagnosticsTrackTails(){
        val m=HudMetrics()
        repeat(10000){
            m.sample(if(it<9900)0.38 else 22.0)
            m.decision(if(it<500)"" else "private_name",if(it<9900)44 else 5000)
        }
        assertTrue(m.summary().contains("0.4 ms"))
        assertTrue(m.summary().contains("44 ms"))
        assertTrue(m.summary().contains("回退 500 次"))
        assertFalse(m.summary().contains("private_name"))
    }
    @Test fun delayedCallbacksDoNotMakeNearDuplicateImagesIndependent(){
        val p=HudPlan(1500)
        p.update(10,2,0)
        assertNull(p.decide("a",1,100,1_000_000_000))
        assertFalse(p.fresh(190,1_016_000_000))
        assertNull(p.decide("a",1,190,1_016_000_000))
        assertFalse(p.fresh(195,999_000_000))
        assertTrue(p.fresh(200,1_032_000_000))
        assertEquals("a",p.decide("a",1,200,1_032_000_000))
        p.update(11,2,0)
        assertNull(p.decide("b",2,210,0))
        assertFalse(p.fresh(241,0))
        assertEquals("b",p.decide("b",2,242,0))
    }
    @Test fun lateIpcRepliesLeaveTimeToRefreshAndKeysOverrideBackoff(){
        val p=HudPlan(1500)
        p.update(1,1,180)
        assertNull(p.decide("akm",2,200))
        assertEquals("akm",p.decide("akm",2,250))
        assertEquals(1200L,p.update(1,2,0,950))
        assertEquals("akm",p.decide("akm",2,2200))
        assertEquals(100L,p.update(1,3,0,4800))
        assertEquals(185L,p.update(1,5,180,4810))
        assertNull(p.decide("akm",2,5000))
    }
    @Test fun repeatedResetsCannotReuseCandidatesAcrossSessions(){
        val p=HudPlan(1500)
        for(i in 1L..100000L){
            p.update(i,2,0)
            assertNull(p.decide("a",1,100,5_000_000))
            if(i%2==0L)p.reset() else p.discardCandidate()
            assertNull(p.decide("a",1,150,55_000_000))
            assertEquals("",p.decide("",0,155))
        }
    }
}
