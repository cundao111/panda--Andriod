package io.flowmap.app

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class WeaponsTest {
    @Test fun defaultsAreIndependentAndOptIn() {
        val data=Weapons.fresh("local.example")
        assertFalse(data.getBoolean("enabled"))
        assertEquals(4,Weapons.list(data).size)
        Weapons.list(data).first().getJSONObject("sensitivity").put("x",1.25)
        val copy=Weapons.list(JSONObject(data.toString()))
        assertEquals(1.25,copy.first().getJSONObject("sensitivity").getDouble("x"),0.0)
        assertEquals(1.0,copy.last().getJSONObject("sensitivity").getDouble("x"),0.0)
        assertEquals("F7",Weapons.keyName(data.getJSONObject("hotkeys").getInt("previous")))
        Weapons.validate(data)
    }
    @Test fun detectsSharedOrReservedShortcut() {
        val data=Weapons.fresh("local.example")
        val gun=Weapons.list(data).first()
        for (k in listOf(65,66,67,68,273,800)) {
            gun.put("manual_key",k)
            assertThrows(IllegalArgumentException::class.java){Weapons.validate(data)}
        }
        gun.put("manual_key",87)
        Weapons.validate(data)
        Weapons.list(data).last().put("manual_key",87)
        assertThrows(IllegalArgumentException::class.java){Weapons.validate(data)}
    }
    @Test fun removeOrDisableInitialSelection() {
        val data=Weapons.fresh("local.example").put("initial","m416")
        Weapons.clearInvalidInitial(data)
        assertTrue(data.has("initial"))
        Weapons.list(data).first().put("enabled",false)
        Weapons.clearInvalidInitial(data)
        assertFalse(data.has("initial"))
        data.put("initial","akm")
        data.getJSONArray("weapons").remove(1)
        Weapons.clearInvalidInitial(data)
        assertFalse(data.has("initial"))
    }
}
