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
    @Test fun catalogPreservesUserProfilesAndCalibration() {
        val data=Weapons.fresh(Weapons.PEACE)
        val original=Weapons.list(data).first()
        original.put("name","My M416").put("manual_key",87)
        original.getJSONObject("sensitivity").put("x",1.3)
        data.put("vision",JSONObject().put("align_icons",true))
        val items=Weapons.catalog("""[["m416","M416"],["extra","akm"],["mg3","MG3"]]""")
        assertEquals(1,Weapons.addPresets(data,items))
        assertEquals(0,Weapons.addPresets(data,items))
        assertEquals("mg3",Weapons.list(data).last().getString("id"))
        assertEquals("My M416",original.getString("name"))
        assertEquals(87,original.getInt("manual_key"))
        assertEquals(1.3,original.getJSONObject("sensitivity").getDouble("x"),0.0)
        assertTrue(data.getJSONObject("vision").getBoolean("builtin"))
        Weapons.enableBuiltin(data,false)
        assertFalse(data.getJSONObject("vision").getBoolean("builtin"))
        assertTrue(data.getJSONObject("vision").getBoolean("align_icons"))
        assertFalse(data.getBoolean("enabled"))
        Weapons.validate(data)
    }
    @Test fun limitsAndPackageAreEnforced() {
        val data=Weapons.fresh(Weapons.PEACE)
        val items=(1..130).associate { "test$it" to "Test $it" }
        assertEquals(124,Weapons.addPresets(data,items))
        assertEquals(128,Weapons.list(data).size)
        val other=Weapons.fresh("local.example")
        assertThrows(IllegalArgumentException::class.java){Weapons.addPresets(other,items)}
        assertThrows(IllegalArgumentException::class.java){Weapons.enableBuiltin(other,true)}
        assertFalse(other.has("vision"))
        assertEquals(4,Weapons.list(other).size)
    }
}
