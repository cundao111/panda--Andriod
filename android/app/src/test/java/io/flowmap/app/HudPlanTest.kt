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
        assertEquals(1500L,p.update(10,2,0))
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
}
